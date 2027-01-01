//! Knowledge-graph builder: deterministic structural layer plus best-effort
//! LLM extraction (Topic/Decision/ActionItem/Mention) with evidence links to
//! transcript segments, persisted via genesis_adapter.

use crate::{genesis_adapter, now, DEFAULT_OLLAMA_ENDPOINT, DEFAULT_OLLAMA_MODEL};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

#[derive(Debug, Deserialize, Default)]
pub(crate) struct ExtractedItem {
    pub(crate) label: String,
    #[serde(default)]
    pub(crate) owner: Option<String>,
    #[serde(default)]
    pub(crate) kind: Option<String>,
    #[serde(default)]
    pub(crate) evidence: Vec<usize>,
    #[serde(default)]
    pub(crate) confidence: Option<f64>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Extraction {
    #[serde(default)]
    pub(crate) topics: Vec<ExtractedItem>,
    #[serde(default)]
    pub(crate) decisions: Vec<ExtractedItem>,
    #[serde(default)]
    pub(crate) action_items: Vec<ExtractedItem>,
    #[serde(default)]
    pub(crate) mentions: Vec<ExtractedItem>,
}

pub(crate) fn parse_extraction(raw: &str) -> Result<Extraction, String> {
    serde_json::from_str(raw).map_err(|e| format!("extraction parse failed: {e}"))
}

pub(crate) fn det_node_id(recording_id: &str, kind: &str, label: &str) -> String {
    let digest = Sha256::digest(format!("{kind}\u{1}{}", label.trim().to_lowercase()).as_bytes());
    let hex: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    format!("gx:{recording_id}:{hex}")
}

/// Ids of previously-extracted rows for this recording (prefix match done in
/// Rust because genesis filters are equality-only). `column` is e.g.
/// "graph_nodes.id"; `prefix` is `gx:{recording_id}:` or `gxe:{recording_id}:`.
pub(crate) fn stale_extraction_ids(
    rows: &[serde_json::Value],
    column: &str,
    prefix: &str,
) -> Vec<String> {
    rows.iter()
        .filter_map(|row| row.get(column).and_then(serde_json::Value::as_str))
        .filter(|id| id.starts_with(prefix))
        .map(str::to_owned)
        .collect()
}

/// The project's own graph node backs the FK that `part_of` edges target.
/// Projects created outside `create_project` may not have one, so make sure it
/// exists before committing any structural edge.
fn ensure_project_node(
    storage: &genesis_block_native::Storage,
    project_id: &str,
    timestamp: &str,
) -> Result<(), String> {
    let existing = genesis_adapter::query(
        storage,
        "graph_nodes",
        &["id"],
        vec![genesis_adapter::eq(
            "graph_nodes",
            "id",
            serde_json::json!(project_id),
        )],
        1,
    )?;
    if !existing.is_empty() {
        return Ok(());
    }
    let label = genesis_adapter::query(
        storage,
        "projects",
        &["name"],
        vec![genesis_adapter::eq(
            "projects",
            "id",
            serde_json::json!(project_id),
        )],
        1,
    )?
    .into_iter()
    .next()
    .map(|row| genesis_adapter::string(&row, "projects.name"))
    .transpose()?
    .unwrap_or_else(|| "Project".to_string());
    genesis_adapter::commit_rows(
        storage,
        vec![genesis_adapter::upsert(
            "graph_nodes",
            serde_json::json!({
                "id": project_id,
                "project_id": project_id,
                "entity_type": "project",
                "entity_id": project_id,
                "label": label,
                "position_x": 50.0,
                "position_y": 17.0,
                "created_at": timestamp,
                "updated_at": timestamp,
            }),
        )],
    )
}

/// Structural layer: meeting node, speaker nodes, spoke_in + part_of edges.
pub(crate) fn structural_mutations(
    project_id: &str,
    recording_id: &str,
    meeting_label: &str,
    speakers: &[(String, String)], // (speaker_id, display_name)
    timestamp: &str,
) -> Vec<genesis_block_native::RelationalRowMutation> {
    let meeting_node = format!("meeting:{recording_id}");
    let system_provenance = "{\"actor\":\"system\"}";
    let mut mutations = vec![
        genesis_adapter::upsert(
            "graph_nodes",
            serde_json::json!({"id": meeting_node, "project_id": project_id, "entity_type": "meeting", "entity_id": recording_id, "label": meeting_label, "position_x": 50.0, "position_y": 50.0, "created_at": timestamp, "updated_at": timestamp}),
        ),
        genesis_adapter::upsert(
            "graph_edges",
            serde_json::json!({"id": format!("edge:{meeting_node}:part_of"), "project_id": project_id, "source_node_id": meeting_node, "target_node_id": project_id, "predicate": "part_of", "epistemic_status": "confirmed", "provenance_json": system_provenance, "created_at": timestamp, "updated_at": timestamp}),
        ),
    ];
    for (speaker_id, display_name) in speakers {
        let speaker_node = format!("speaker:{speaker_id}");
        mutations.push(genesis_adapter::upsert("graph_nodes", serde_json::json!({"id": speaker_node, "project_id": project_id, "entity_type": "speaker", "entity_id": speaker_id, "label": display_name, "position_x": 30.0, "position_y": 70.0, "created_at": timestamp, "updated_at": timestamp})));
        mutations.push(genesis_adapter::upsert("graph_edges", serde_json::json!({"id": format!("edge:{speaker_node}:spoke_in:{recording_id}"), "project_id": project_id, "source_node_id": speaker_node, "target_node_id": meeting_node, "predicate": "spoke_in", "epistemic_status": "confirmed", "provenance_json": system_provenance, "created_at": timestamp, "updated_at": timestamp})));
    }
    mutations
}

/// LLM-extraction layer. Each entity becomes one `graph_nodes` row plus one
/// `graph_edges` row linking it back to the meeting node; the edge's
/// `provenance_json` carries the evidence segment ids, confidence and model
/// run id, and `epistemic_status` is `"ai_proposed"` so it is never
/// indistinguishable from structural (`"confirmed"`) truth. The edge id
/// reuses the 16 hex characters `det_node_id` appends as its final 16 bytes
/// (pure ASCII, so the slice always lands on a char boundary regardless of
/// what `recording_id` contains) — that suffix is the entity's content hash,
/// so it is already unique per entity and reusing it keeps the edge id
/// deterministic too.
pub(crate) fn extraction_mutations(
    project_id: &str,
    recording_id: &str,
    model_run_id: &str,
    extraction: &Extraction,
    segment_ids: &[String],
    timestamp: &str,
) -> Vec<genesis_block_native::RelationalRowMutation> {
    let meeting_node = format!("meeting:{recording_id}");
    let mut mutations = Vec::new();
    let groups: [(&str, &Vec<ExtractedItem>); 4] = [
        ("topic", &extraction.topics),
        ("decision", &extraction.decisions),
        ("action_item", &extraction.action_items),
        ("mention", &extraction.mentions),
    ];
    for (kind, items) in groups {
        for item in items {
            if item.label.trim().is_empty() {
                continue;
            }
            let node_id = det_node_id(recording_id, kind, &item.label);
            let evidence: Vec<&str> = item
                .evidence
                .iter()
                .filter_map(|index| segment_ids.get(*index).map(String::as_str))
                .collect();
            let provenance = serde_json::json!({
                "actor": "ai",
                "modelRunId": model_run_id,
                "evidenceSegmentIds": evidence,
                "confidence": item.confidence,
                "owner": item.owner,
                "kind": item.kind,
            })
            .to_string();
            mutations.push(genesis_adapter::upsert("graph_nodes", serde_json::json!({"id": node_id, "project_id": project_id, "entity_type": kind, "entity_id": node_id, "label": item.label, "position_x": 70.0, "position_y": 30.0, "created_at": timestamp, "updated_at": timestamp})));
            mutations.push(genesis_adapter::upsert("graph_edges", serde_json::json!({"id": format!("gxe:{recording_id}:{}", &node_id[node_id.len() - 16..]), "project_id": project_id, "source_node_id": node_id, "target_node_id": meeting_node, "predicate": "extracted_from", "epistemic_status": "ai_proposed", "provenance_json": provenance, "created_at": timestamp, "updated_at": timestamp})));
        }
    }
    mutations
}

const EXTRACTION_PROMPT_HEADER: &str = r#"You are a meeting-analysis assistant. From the numbered transcript below, extract entities as STRICT JSON with this exact shape (no prose, no markdown):
{"topics":[{"label":"...","evidence":[segment numbers],"confidence":0.0}],
 "decisions":[{"label":"...","evidence":[...],"confidence":0.0}],
 "actionItems":[{"label":"who does what by when","owner":"speaker name or null","evidence":[...],"confidence":0.0}],
 "mentions":[{"label":"...","kind":"person|project|organization|other","evidence":[...],"confidence":0.0}]}
Labels must be in the transcript's language (Thai stays Thai). Evidence lists the segment numbers that support each item. Use [] when a category has nothing.
Transcript:
"#;

/// The local summary/intent LLM must run on this machine. A transcript must
/// never reach a non-loopback host through this provider row; leaving the
/// machine is only allowed via the user-configured cloud fallback, which has
/// its own admission policy. Same rule as the meeting-agent endpoint check.
fn require_loopback_llm_endpoint(endpoint: &str) -> Result<(), String> {
    let invalid = || "summary/intent model endpoint must be a loopback http(s) address".to_string();
    let url = reqwest::Url::parse(endpoint).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid());
    }
    let loopback = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        Some(url::Host::Domain(domain)) => domain.eq_ignore_ascii_case("localhost"),
        None => false,
    };
    if loopback {
        Ok(())
    } else {
        Err(invalid())
    }
}

pub(crate) fn llm_provider_config(
    storage: &genesis_block_native::Storage,
) -> Result<(String, String), String> {
    let row = genesis_adapter::query(
        storage,
        "model_providers",
        &["config_json", "enabled"],
        vec![genesis_adapter::eq(
            "model_providers",
            "id",
            serde_json::json!("ollama-summary-intent"),
        )],
        1,
    )?
    .into_iter()
    .next()
    .ok_or_else(|| "summary/intent model provider is not configured".to_string())?;
    let enabled = row
        .get("model_providers.enabled")
        .and_then(|value| {
            value
                .as_bool()
                .or_else(|| value.as_i64().map(|number| number != 0))
        })
        .unwrap_or(false);
    if !enabled {
        return Err("summary/intent model provider is disabled".to_string());
    }
    let config = row
        .get("model_providers.config_json")
        .and_then(serde_json::Value::as_str)
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok())
        .unwrap_or(serde_json::Value::Null);
    let endpoint = config
        .get("endpoint")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(DEFAULT_OLLAMA_ENDPOINT)
        .to_string();
    require_loopback_llm_endpoint(&endpoint)?;
    let model = config
        .get("model")
        .and_then(serde_json::Value::as_str)
        .unwrap_or(DEFAULT_OLLAMA_MODEL)
        .to_string();
    let model = resolve_available_model(&endpoint, model);
    Ok((endpoint, model))
}

/// The configured model name is a preference, not a guarantee — users install
/// whatever they like into Ollama. If the endpoint is reachable and does NOT
/// have the configured model, fall back to an installed model instead of
/// letting every downstream call 404. Unreachable endpoint: keep the
/// configured name and let the caller surface the connection error.
///
/// The fallback must skip embedding-only models (e.g. `bge-m3`, commonly
/// installed for RAG alongside chat models): `/api/chat` answers those with
/// a 400 `"<model>" does not support chat`, not a helpful "try another
/// model" — so a naive "take the first tag" fallback can pick a model that
/// can never serve a summary. `/api/tags` reports each model's
/// `capabilities` (Ollama >= 0.9); an entry advertising `"completion"` is
/// chat-capable. A model with no `capabilities` field at all (older Ollama)
/// is assumed usable rather than skipped, so this stays a no-op against
/// those servers.
fn resolve_available_model(endpoint: &str, configured: String) -> String {
    let Ok(client) = llm_endpoint_client(std::time::Duration::from_secs(3)) else {
        return configured;
    };
    let Ok(response) = client.get(format!("{endpoint}/api/tags")).send() else {
        return configured;
    };
    let Ok(tags) = response.json::<serde_json::Value>() else {
        return configured;
    };
    let Some(models) = tags.get("models").and_then(serde_json::Value::as_array) else {
        return configured;
    };
    fn name_of(model: &serde_json::Value) -> Option<&str> {
        model.get("name").and_then(serde_json::Value::as_str)
    }
    let is_chat_capable = |model: &serde_json::Value| {
        model
            .get("capabilities")
            .and_then(serde_json::Value::as_array)
            .map(|caps| caps.iter().any(|cap| cap.as_str() == Some("completion")))
            .unwrap_or(true)
    };
    if models.is_empty()
        || models
            .iter()
            .filter_map(name_of)
            .any(|name| name == configured)
    {
        return configured;
    }
    models
        .iter()
        .find(|model| is_chat_capable(model))
        .and_then(name_of)
        .map(str::to_string)
        .unwrap_or(configured)
}

/// The HTTP client for every request to the summary/intent endpoint.
///
/// The endpoint is checked once, as an address. That check says nothing about
/// where a request ends up if the client is free to go elsewhere, so the client
/// is not: it does not follow redirects (a `3xx` comes back as the response,
/// and the callers treat it as a failed answer), and it does not route through
/// a system or environment proxy. Same settings as the meeting-agent and task
/// clients.
fn llm_endpoint_client(
    timeout: std::time::Duration,
) -> Result<reqwest::blocking::Client, reqwest::Error> {
    reqwest::blocking::Client::builder()
        .timeout(timeout)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

/// Appended to the "unreachable" message only. `is_connection_error` and the job
/// engine classify by `contains("LLM endpoint unreachable")`, so the prefix must
/// stay intact and this text must not contain the other transient markers.
pub(crate) const LOCAL_LLM_SETUP_HINT: &str =
    " — ยังไม่พบตัวสรุปประชุมในเครื่อง: ติดตั้ง Ollama (ollama.com) แล้วรัน ollama pull llama3.1:8b";

/// Context window asked of the local model. Left unset, Ollama picks 4096 on
/// GPUs under 24 GB, which a meeting of about fifteen minutes overflows.
pub(crate) const LLM_CONTEXT_TOKENS: usize = 8192;

/// A deliberately high guess at how many tokens `text` costs: models differ
/// more than twofold on Thai. Measured on 2027-01-01, the worst was 0.60 per
/// character of Thai and 0.23 of English.
pub(crate) fn estimate_tokens(text: &str) -> usize {
    let (ascii, other) = text.chars().fold((0, 0), |(ascii, other), c| {
        if c.is_ascii() {
            (ascii + 1, other)
        } else {
            (ascii, other + 1)
        }
    });
    // Tenths of a token per character.
    (ascii * 5 + other * 7usize).div_ceil(10)
}

pub(crate) fn call_llm(endpoint: &str, model: &str, prompt: &str) -> Result<String, String> {
    call_llm_shaped(endpoint, model, prompt, serde_json::json!("json"))
}

/// [`call_llm`] with the reply constrained to `format`: `"json"` or a JSON
/// schema.
pub(crate) fn call_llm_shaped(
    endpoint: &str,
    model: &str,
    prompt: &str,
    format: serde_json::Value,
) -> Result<String, String> {
    #[derive(Deserialize)]
    struct ChatMessage {
        content: String,
    }
    #[derive(Deserialize)]
    struct ChatResponse {
        message: ChatMessage,
    }
    let response = llm_endpoint_client(std::time::Duration::from_secs(600))
        .map_err(|e| e.to_string())?
        .post(format!("{endpoint}/api/chat"))
        .json(&serde_json::json!({
            "model": model,
            "messages": [{"role": "user", "content": prompt}],
            "stream": false,
            "format": format,
            // A thinking model otherwise reasons until the context is full and
            // returns an empty answer.
            "think": false,
            // Without this some runners drop the start of an over-long
            // prompt, instructions included, and answer anyway.
            "truncate": false,
            "options": {"num_ctx": LLM_CONTEXT_TOKENS},
        }))
        .send()
        .map_err(|e| send_error_message(endpoint, &e))?;
    if !response.status().is_success() {
        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(format!(
                "LLM endpoint returned {status} — Ollama ทำงานอยู่แต่ยังไม่มีโมเดล {model}: รัน ollama pull {model}"
            ));
        }
        if response
            .text()
            .is_ok_and(|body| body.contains("context size") || body.contains("context length"))
        {
            return Err(format!(
                "LLM endpoint returned {status} — ข้อความยาวเกินขนาด context ของโมเดล {model}"
            ));
        }
        return Err(format!("LLM endpoint returned {status}"));
    }
    response
        .json::<ChatResponse>()
        .map(|r| r.message.content)
        .map_err(|e| e.to_string())
}

/// Error text for a failed `send()` in [`call_llm`].
///
/// A timeout and a connection failure are NOT the same condition and must not
/// share wording: `cloud_executor::is_connection_error` matches on
/// "LLM endpoint unreachable" to decide whether to retry the prompt in the
/// cloud, and a slow-but-working Ollama is a *reachable* endpoint — shipping
/// that user's transcript to a cloud provider because their machine was busy
/// would violate the local-first contract. Mirrors the `e.is_timeout()` idiom
/// `cloud_executor::custom_llm` already uses for the same distinction.
///
/// Factored out of `call_llm` so the mapping is testable against real
/// `reqwest::Error`s without waiting out the 600s production timeout above;
/// see `a_slow_but_reachable_endpoint_is_a_timeout_not_a_connection_failure`.
fn send_error_message(endpoint: &str, e: &reqwest::Error) -> String {
    if e.is_timeout() {
        format!("LLM endpoint timed out at {endpoint}: {e}")
    } else {
        format!("LLM endpoint unreachable at {endpoint}: {e}{LOCAL_LLM_SETUP_HINT}")
    }
}

/// The label the meeting node carries in the graph.
///
/// Resolved from the ledger rather than passed in by the caller, because a
/// queued job has to be able to run itself: the Zoom importer used to hand
/// the meeting topic down through four call frames, which meant the same
/// build triggered from the retry button silently produced a
/// differently-labelled meeting node. Zoom's topic is recovered from the
/// `external_meeting_links` row it already writes; anything else falls back
/// to the project name.
pub(crate) fn meeting_label(
    storage: &genesis_block_native::Storage,
    project_id: &str,
    recording_id: &str,
) -> String {
    let topic = genesis_adapter::query(
        storage,
        "external_meeting_links",
        &["payload_json"],
        vec![genesis_adapter::eq(
            "external_meeting_links",
            "recording_id",
            serde_json::json!(recording_id),
        )],
        1,
    )
    .ok()
    .and_then(|rows| rows.into_iter().next())
    .and_then(|row| {
        let raw = row.get("external_meeting_links.payload_json")?.clone();
        let parsed = raw
            .as_str()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
            .unwrap_or(raw);
        parsed
            .get("topic")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    })
    .filter(|topic| !topic.trim().is_empty());
    if let Some(topic) = topic {
        return topic;
    }
    genesis_adapter::query(
        storage,
        "projects",
        &["name"],
        vec![genesis_adapter::eq(
            "projects",
            "id",
            serde_json::json!(project_id),
        )],
        1,
    )
    .ok()
    .and_then(|rows| rows.into_iter().next())
    .and_then(|row| {
        row.get("projects.name")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    })
    .filter(|name| !name.trim().is_empty())
    .unwrap_or_else(|| "Meeting".to_string())
}

/// Queues a graph build for a recording whose transcript is ready.
///
/// This used to seed its own job row and spawn a detached thread, so a build
/// that died with the process left a `running` row nothing would ever
/// finish, and an LLM outage lost the extraction layer outright. The engine
/// owns both now. `trigger_job_id`, when given, is the job that caused this
/// one (usually `zoom.import`) — a queueing failure is reported against it
/// because that job may already have said `completed`.
pub(crate) fn queue_graph_build(
    engine: &crate::job_engine::JobEngine,
    storage: &genesis_block_native::Storage,
    project_id: &str,
    recording_id: &str,
    trigger_job_id: Option<&str>,
) {
    let Err(message) = engine.enqueue(
        crate::job_engine::JobKind::GraphBuild,
        project_id,
        Some(recording_id),
    ) else {
        return;
    };
    let Some(trigger_job_id) = trigger_job_id else {
        crate::logging::log_line!("[jobs] graph build could not be queued: {message}");
        return;
    };
    let _ = genesis_adapter::commit_rows(
        storage,
        vec![genesis_adapter::upsert(
            "job_events",
            serde_json::json!({
                "id": Uuid::new_v4().to_string(),
                "job_id": trigger_job_id,
                "status": "failed",
                "message": format!("graph build could not be queued: {message}"),
                "created_at": now(),
            }),
        )],
    );
}

pub(crate) fn run_graph_build(
    storage: &genesis_block_native::Storage,
    project_id: &str,
    recording_id: &str,
    meeting_label: &str,
    job_id: &str,
) -> Result<(), String> {
    // 1) Structural layer (always succeeds independently of the LLM).
    // `query_all` pages past the engine's single-read ceiling, so a long
    // recording's tail reaches both the evidence-segment-id list and the LLM
    // prompt.
    let mut segment_rows = genesis_adapter::query_all(
        storage,
        "transcript_segments",
        &["id", "start_ms", "text", "speaker_id"],
        vec![genesis_adapter::eq(
            "transcript_segments",
            "recording_id",
            serde_json::json!(recording_id),
        )],
    )?;
    segment_rows.sort_by_key(|row| {
        row.get("transcript_segments.start_ms")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(0)
    });

    // Speakers for the `spoke_in` edges must be scoped to *this recording*,
    // not the whole project: a project can hold multiple recordings, and
    // asserting a "confirmed" spoke_in edge for a speaker who spoke in a
    // different recording of the same project would violate the
    // epistemic-status rule. genesis_adapter filters are equality-only, so
    // there's no `id IN (...)` query — collect this recording's speaker ids
    // from its transcript segments and speaker turns, then resolve display
    // names by pulling the project's speakers (capped, like every other
    // query here) and keeping only the ids that are actually in scope.
    let mut recording_speaker_ids: std::collections::HashSet<String> = segment_rows
        .iter()
        .filter_map(|row| {
            row.get("transcript_segments.speaker_id")
                .and_then(serde_json::Value::as_str)
        })
        .map(str::to_owned)
        .collect();
    let turn_rows = genesis_adapter::query_all(
        storage,
        "speaker_turns",
        &["speaker_id"],
        vec![genesis_adapter::eq(
            "speaker_turns",
            "recording_id",
            serde_json::json!(recording_id),
        )],
    )?;
    recording_speaker_ids.extend(turn_rows.iter().filter_map(|row| {
        row.get("speaker_turns.speaker_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    }));

    let speaker_rows = genesis_adapter::query_all(
        storage,
        "speakers",
        &["id", "display_name"],
        vec![genesis_adapter::eq(
            "speakers",
            "project_id",
            serde_json::json!(project_id),
        )],
    )?;
    let speakers: Vec<(String, String)> = speaker_rows
        .iter()
        .filter_map(|row| {
            let id = row.get("speakers.id")?.as_str()?.to_string();
            if !recording_speaker_ids.contains(&id) {
                return None;
            }
            Some((id, row.get("speakers.display_name")?.as_str()?.to_string()))
        })
        .collect();
    let timestamp = now();
    ensure_project_node(storage, project_id, &timestamp)?;
    genesis_adapter::commit_rows(
        storage,
        structural_mutations(
            project_id,
            recording_id,
            meeting_label,
            &speakers,
            &timestamp,
        ),
    )?;
    let _ = crate::set_job_status(storage, job_id, "running", Some(20), None);

    // 2) Find (but do not yet delete) old extraction rows for this recording,
    //    so a re-run replaces rather than duplicates them. These queries are
    //    filtered by project_id (the only equality filter available — prefix
    //    filtering happens in Rust) and read whole via paging, so a re-run
    //    always sees every prior gx:/gxe: row it must replace.
    let node_rows = genesis_adapter::query_all(
        storage,
        "graph_nodes",
        &["id"],
        vec![genesis_adapter::eq(
            "graph_nodes",
            "project_id",
            serde_json::json!(project_id),
        )],
    )?;
    let edge_rows = genesis_adapter::query_all(
        storage,
        "graph_edges",
        &["id"],
        vec![genesis_adapter::eq(
            "graph_edges",
            "project_id",
            serde_json::json!(project_id),
        )],
    )?;
    // Computed here (queries happen where they always did) but NOT committed
    // yet: deleting the prior extraction before the LLM call means an
    // ordinary failure (Ollama not running) destroys the previous good
    // extraction and produces nothing. The delete is folded into the same
    // commit as the fresh insert below, once parse_extraction has actually
    // succeeded — extraction ids are deterministic, so delete+insert in one
    // batch is still idempotent.
    let mut cleanup = Vec::new();
    for id in stale_extraction_ids(
        &edge_rows,
        "graph_edges.id",
        &format!("gxe:{recording_id}:"),
    ) {
        cleanup.push(genesis_adapter::delete("graph_edges", &id));
    }
    for id in stale_extraction_ids(&node_rows, "graph_nodes.id", &format!("gx:{recording_id}:")) {
        cleanup.push(genesis_adapter::delete("graph_nodes", &id));
    }

    // 3) LLM extraction (best-effort by design, but a failure fails the JOB so
    //    the user can retry — structural graph above is already committed,
    //    and the prior extraction (if any) is untouched since its cleanup
    //    hasn't been committed yet).
    let segment_ids: Vec<String> = segment_rows
        .iter()
        .filter_map(|row| {
            row.get("transcript_segments.id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned)
        })
        .collect();
    let mut prompt = String::from(EXTRACTION_PROMPT_HEADER);
    for (index, row) in segment_rows.iter().enumerate() {
        let text = row
            .get("transcript_segments.text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        prompt.push_str(&format!("[{index}] {text}\n"));
    }
    let (endpoint, model) = llm_provider_config(storage)?;
    let _ = crate::set_job_status(storage, job_id, "running", Some(40), None);
    // Tier-3 cloud fallback inputs. The policy DB lives in the app data
    // directory, which is the parent of the GenesisDB directory this Storage
    // was opened at (lib.rs::app_state opens it at `<app data dir>/genesisdb`).
    // Deriving it from the Storage already in hand keeps the path off
    // start_graph_build's signature, which runs on a detached worker thread
    // with no AppState in scope.
    let data_root = storage.path.parent().ok_or_else(|| {
        "cannot locate the app data directory from the graph storage path".to_string()
    })?;
    let policy_conn = crate::paired_devices_connection_at(data_root).map_err(|e| e.to_string())?;
    // The fallback itself lives in cloud_executor.rs, which is the module
    // allowed to handle key-bearing cloud configs; see the guard note there.
    let cloud = crate::cloud_executor::first_configured_llm_provider();
    // `runtime_location` is reported back by the fallback because only it
    // knows which transport actually produced the text; recording a hardcoded
    // "local" here would make the model_runs audit row false for every
    // cloud-fallback build.
    let execution = crate::cloud_executor::call_llm_with_fallback(
        || call_llm(&endpoint, &model, &prompt),
        &endpoint,
        &model,
        &prompt,
        cloud.as_ref(),
        &policy_conn,
    )?;
    let extraction = parse_extraction(&execution.text)?;
    let _ = crate::set_job_status(storage, job_id, "running", Some(80), None);

    let model_run_id = Uuid::new_v4().to_string();
    let timestamp = now();
    // The prior extraction's cleanup deletes and the fresh insert land in one
    // commit — only now that the new extraction has actually parsed.
    let mut mutations = cleanup;
    if execution.runtime_location == crate::cloud_executor::RUNTIME_CLOUD {
        mutations.push(genesis_adapter::upsert(
            "model_providers",
            serde_json::json!({
                "id": execution.provider_id,
                "label": execution.provider_label,
                "runtime_location": execution.runtime_location,
                "kind": "summary_intent",
                "enabled": true,
                "config_json": {
                    "endpoint": execution.endpoint,
                    "model": execution.model_name,
                },
                "created_at": timestamp,
                "updated_at": timestamp,
            }),
        ));
    }
    mutations.push(genesis_adapter::upsert(
        "model_runs",
        serde_json::json!({
            "id": model_run_id,
            "recording_id": recording_id,
            "provider_id": execution.provider_id,
            "model_name": execution.model_name,
            "task_kind": "graph_extraction",
            "runtime_location": execution.runtime_location,
            "input_ref": recording_id,
            "output_ref": format!("graph:{recording_id}"),
            "parameters_json": {"endpoint": execution.endpoint},
            "created_at": timestamp,
        }),
    ));
    mutations.extend(extraction_mutations(
        project_id,
        recording_id,
        &model_run_id,
        &extraction,
        &segment_ids,
        &timestamp,
    ));
    genesis_adapter::commit_rows(storage, mutations)
}

/// Manual retry surface for a failed/never-run graph build.
///
/// Enqueues rather than spawning, so pressing it twice queues one build and
/// a failed build is retried by policy instead of by the user noticing.
#[tauri::command]
pub(crate) fn graph_build_start(
    project_id: String,
    recording_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> crate::AppResult<()> {
    state
        .jobs
        .enqueue(
            crate::job_engine::JobKind::GraphBuild,
            &project_id,
            Some(&recording_id),
        )
        .map(|_| ())
        .map_err(crate::AppError::Genesis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_llm_endpoint_must_be_loopback() {
        for ok in [
            "http://127.0.0.1:11434",
            "http://127.0.0.1:11434/",
            "http://localhost:11434",
            "http://[::1]:11434",
        ] {
            assert!(require_loopback_llm_endpoint(ok).is_ok(), "{ok}");
        }
        for bad in [
            "http://192.168.1.20:11434",
            "https://api.example.com",
            "http://example.com:11434",
            "http://127.0.0.1@evil.example:11434",
            "http://user:pw@127.0.0.1:11434",
            "ftp://127.0.0.1",
            "not a url",
            "",
        ] {
            assert!(require_loopback_llm_endpoint(bad).is_err(), "{bad}");
        }
    }
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Mutex;

    const EXTRACTION_FIXTURE: &str = r#"{
      "topics": [{"label": "Q3 roadmap", "evidence": [0, 2], "confidence": 0.8}],
      "decisions": [{"label": "Ship zoom import in August", "evidence": [2], "confidence": 0.7}],
      "actionItems": [{"label": "Boss drafts the release note", "owner": "p:boss", "evidence": [3], "confidence": 0.9}],
      "mentions": [{"label": "GenesisBlockDB", "kind": "project", "evidence": [1], "confidence": 0.6}]
    }"#;

    static LLM_CLOUD_TEST_LOCK: Mutex<()> = Mutex::new(());

    struct LlmCloudConfigReset;

    impl Drop for LlmCloudConfigReset {
        fn drop(&mut self) {
            crate::cloud_executor::set_test_llm_cloud_config(None);
        }
    }

    fn clear_test_cloud_config() -> LlmCloudConfigReset {
        crate::cloud_executor::set_test_llm_cloud_config(None);
        LlmCloudConfigReset
    }

    #[test]
    fn extraction_parses_with_tolerant_defaults() {
        let extraction = parse_extraction(EXTRACTION_FIXTURE).unwrap();
        assert_eq!(extraction.topics.len(), 1);
        assert_eq!(extraction.action_items[0].owner.as_deref(), Some("p:boss"));
        // Missing arrays default to empty instead of failing.
        let sparse = parse_extraction(r#"{"topics": []}"#).unwrap();
        assert!(sparse.decisions.is_empty());
    }

    #[test]
    fn det_node_ids_are_stable_and_recording_scoped() {
        let a = det_node_id("rec-1", "topic", "Q3 roadmap");
        assert_eq!(a, det_node_id("rec-1", "topic", "Q3 roadmap"));
        assert_ne!(a, det_node_id("rec-2", "topic", "Q3 roadmap"));
        assert!(a.starts_with("gx:rec-1:"));
    }

    #[test]
    fn stale_ids_filter_matches_only_this_recordings_extractions() {
        let rows = vec![
            serde_json::json!({"graph_nodes.id": "gx:rec-1:aaaa"}),
            serde_json::json!({"graph_nodes.id": "gx:rec-2:bbbb"}),
            serde_json::json!({"graph_nodes.id": "meeting:rec-1"}),
            serde_json::json!({"graph_nodes.id": "some-note"}),
        ];
        assert_eq!(
            stale_extraction_ids(&rows, "graph_nodes.id", "gx:rec-1:"),
            vec!["gx:rec-1:aaaa".to_string()]
        );
    }

    #[test]
    fn extraction_mutations_carry_evidence_in_edge_provenance() {
        let extraction = parse_extraction(EXTRACTION_FIXTURE).unwrap();
        let segment_ids = vec![
            "s0".to_string(),
            "s1".to_string(),
            "s2".to_string(),
            "s3".to_string(),
        ];
        let mutations =
            extraction_mutations("p1", "rec-1", "run-1", &extraction, &segment_ids, "t");
        // 4 entities → 4 nodes + 4 edges.
        assert_eq!(mutations.len(), 8);
        let edge = mutations
            .iter()
            .find_map(|m| (m.table == "graph_edges").then(|| m.values.clone()))
            .unwrap();
        let provenance: serde_json::Value =
            serde_json::from_str(edge["provenance_json"].as_str().unwrap()).unwrap();
        assert_eq!(provenance["actor"], "ai");
        assert!(provenance["evidenceSegmentIds"]
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v.as_str().unwrap().starts_with('s')));
        assert_eq!(edge["epistemic_status"], "ai_proposed");
    }

    fn open_storage() -> (std::path::PathBuf, genesis_block_native::Storage) {
        let path = std::env::temp_dir().join(format!("fung-graph-test-{}", Uuid::new_v4()));
        let storage = genesis_block_native::Storage::open(genesis_block_native::OpenOptions {
            path: path.join("genesisdb").display().to_string(),
            page_cache_mb: Some(16),
            read_only: Some(false),
            vector_dim: Some(4),
            retention: None,
        })
        .unwrap();
        crate::genesis_adapter::install(&storage).unwrap();
        (path, storage)
    }

    fn seed_graph_inputs(
        storage: &genesis_block_native::Storage,
        local_endpoint: &str,
        local_model: &str,
    ) {
        let local_config = serde_json::json!({
            "endpoint": local_endpoint,
            "model": local_model,
        })
        .to_string();
        crate::genesis_adapter::commit_rows(
            storage,
            vec![
                crate::genesis_adapter::upsert(
                    "projects",
                    serde_json::json!({"id":"p1","name":"Weekly sync","storage_path":"s","active_recording_id":null,"created_at":"t","updated_at":"t"}),
                ),
                crate::genesis_adapter::upsert(
                    "recordings",
                    serde_json::json!({"id":"r1","project_id":"p1","source":"import","input_path":null,"canonical_audio_path":"c","status":"completed","duration_ms":10,"created_at":"t","updated_at":"t"}),
                ),
                crate::genesis_adapter::upsert(
                    "transcript_segments",
                    serde_json::json!({"id":"s1","project_id":"p1","recording_id":"r1","speaker_id":null,"start_ms":0,"end_ms":1000,"text":"Discuss the Q3 roadmap.","confidence":0.9,"created_at":"t","updated_at":"t"}),
                ),
                crate::genesis_adapter::upsert(
                    "model_providers",
                    serde_json::json!({"id":"ollama-summary-intent","label":"Ollama / llama.cpp","runtime_location":"local","kind":"summary_intent","enabled":true,"config_json":local_config,"created_at":"t","updated_at":"t"}),
                ),
            ],
        )
        .unwrap();
    }

    fn save_llm_policy(app_data: &std::path::Path, enabled: bool, daily_cap: u32) {
        let conn = crate::paired_devices_connection_at(app_data).unwrap();
        crate::policy::save_policy(
            &conn,
            &crate::policy::TierPolicy {
                stt_cloud_enabled: false,
                llm_cloud_enabled: enabled,
                daily_cap,
            },
        )
        .unwrap();
    }

    fn serve_llm_responses(status_line: &'static str, bodies: Vec<String>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            for body in bodies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                let mut request = [0u8; 8192];
                let _ = stream.read(&mut request);
                let response = format!(
                    "{status_line}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        format!("http://{addr}")
    }

    fn serve_local_ollama(extraction: &'static str) -> String {
        let tags = r#"{"models":[{"name":"llama3.1:8b"}]}"#;
        serve_llm_responses(
            "HTTP/1.1 200 OK",
            vec![
                tags.to_string(),
                format!(
                    "{{\"message\":{{\"content\":{}}}}}",
                    serde_json::to_string(extraction).unwrap()
                ),
            ],
        )
    }

    #[test]
    fn structural_commit_succeeds_for_a_project_seeded_without_a_graph_node() {
        let (path, storage) = open_storage();
        // Mirrors the Zoom import seed: a project row with no graph_nodes row.
        crate::genesis_adapter::commit_rows(&storage, vec![
            crate::genesis_adapter::upsert("projects", serde_json::json!({"id":"p1","name":"Weekly sync","storage_path":"s","active_recording_id":null,"created_at":"t","updated_at":"t"})),
            crate::genesis_adapter::upsert("recordings", serde_json::json!({"id":"r1","project_id":"p1","source":"import","input_path":null,"canonical_audio_path":"c","status":"completed","duration_ms":10,"created_at":"t","updated_at":"t"})),
        ]).unwrap();

        ensure_project_node(&storage, "p1", "t").unwrap();
        crate::genesis_adapter::commit_rows(
            &storage,
            structural_mutations(
                "p1",
                "r1",
                "Weekly sync",
                &[("s1".to_string(), "Boss".to_string())],
                "t",
            ),
        )
        .expect("structural commit must not violate the graph_edges foreign key");

        let nodes = crate::genesis_adapter::query(
            &storage,
            "graph_nodes",
            &["id"],
            vec![crate::genesis_adapter::eq(
                "graph_nodes",
                "project_id",
                serde_json::json!("p1"),
            )],
            100,
        )
        .unwrap();
        // project + meeting + speaker
        assert_eq!(nodes.len(), 3);
        let edges = crate::genesis_adapter::query(
            &storage,
            "graph_edges",
            &["id"],
            vec![crate::genesis_adapter::eq(
                "graph_edges",
                "project_id",
                serde_json::json!("p1"),
            )],
            100,
        )
        .unwrap();
        // part_of + spoke_in
        assert_eq!(edges.len(), 2);

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn ensure_project_node_is_idempotent_and_keeps_the_existing_label() {
        let (path, storage) = open_storage();
        crate::genesis_adapter::commit_rows(&storage, vec![
            crate::genesis_adapter::upsert("projects", serde_json::json!({"id":"p1","name":"Weekly sync","storage_path":"s","active_recording_id":null,"created_at":"t","updated_at":"t"})),
            crate::genesis_adapter::upsert("graph_nodes", serde_json::json!({"id":"p1","project_id":"p1","entity_type":"project","entity_id":"p1","label":"Renamed by user","position_x":50.0,"position_y":17.0,"created_at":"t","updated_at":"t"})),
        ]).unwrap();

        ensure_project_node(&storage, "p1", "t2").unwrap();

        let rows = crate::genesis_adapter::query(
            &storage,
            "graph_nodes",
            &["id", "label"],
            vec![crate::genesis_adapter::eq(
                "graph_nodes",
                "id",
                serde_json::json!("p1"),
            )],
            10,
        )
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0]["graph_nodes.label"], "Renamed by user",
            "must not overwrite a user-edited label"
        );

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn a_failed_llm_call_leaves_the_prior_extraction_intact() {
        let _cloud_seam = LLM_CLOUD_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _cloud_config = clear_test_cloud_config();
        let (path, storage) = open_storage();
        crate::genesis_adapter::commit_rows(&storage, vec![
            crate::genesis_adapter::upsert("projects", serde_json::json!({"id":"p1","name":"Weekly sync","storage_path":"s","active_recording_id":null,"created_at":"t","updated_at":"t"})),
            crate::genesis_adapter::upsert("recordings", serde_json::json!({"id":"r1","project_id":"p1","source":"import","input_path":null,"canonical_audio_path":"c","status":"completed","duration_ms":10,"created_at":"t","updated_at":"t"})),
        ]).unwrap();
        ensure_project_node(&storage, "p1", "t").unwrap();

        // Seed a prior extraction node, as a previous successful run would
        // have left behind.
        let prior_node_id = det_node_id("r1", "topic", "Prior topic");
        crate::genesis_adapter::commit_rows(&storage, vec![
            crate::genesis_adapter::upsert("graph_nodes", serde_json::json!({"id": prior_node_id, "project_id":"p1","entity_type":"topic","entity_id":prior_node_id,"label":"Prior topic","position_x":70.0,"position_y":30.0,"created_at":"t","updated_at":"t"})),
        ]).unwrap();

        // No model_providers row exists (e.g. Ollama not configured/running),
        // so llm_provider_config fails before any network call.
        let outcome = run_graph_build(&storage, "p1", "r1", "Weekly sync", "job-does-not-exist");
        assert!(
            outcome.is_err(),
            "a missing LLM provider must fail the build"
        );

        let nodes = crate::genesis_adapter::query(
            &storage,
            "graph_nodes",
            &["id"],
            vec![crate::genesis_adapter::eq(
                "graph_nodes",
                "id",
                serde_json::json!(prior_node_id),
            )],
            1,
        )
        .unwrap();
        assert_eq!(
            nodes.len(),
            1,
            "a failed LLM call must not delete the prior extraction"
        );

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn local_graph_build_persists_local_effective_provenance() {
        let _cloud_seam = LLM_CLOUD_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _cloud_config = clear_test_cloud_config();
        let endpoint = serve_local_ollama(EXTRACTION_FIXTURE);
        let (path, storage) = open_storage();
        seed_graph_inputs(&storage, &endpoint, "llama3.1:8b");
        save_llm_policy(&path, false, 20);

        run_graph_build(&storage, "p1", "r1", "Weekly sync", "job-does-not-exist").unwrap();

        let runs = crate::genesis_adapter::query(
            &storage,
            "model_runs",
            &[
                "provider_id",
                "model_name",
                "runtime_location",
                "parameters_json",
            ],
            vec![crate::genesis_adapter::eq(
                "model_runs",
                "recording_id",
                serde_json::json!("r1"),
            )],
            1,
        )
        .unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0]["model_runs.provider_id"], "ollama-summary-intent");
        assert_eq!(runs[0]["model_runs.model_name"], "llama3.1:8b");
        assert_eq!(runs[0]["model_runs.runtime_location"], "local");
        assert_eq!(runs[0]["model_runs.parameters_json"]["endpoint"], endpoint);

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn whitespace_llm_key_is_treated_as_unconfigured_before_fallback() {
        let _cloud_seam = LLM_CLOUD_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _cloud_config = clear_test_cloud_config();
        crate::cloud_executor::set_test_custom_llm_provider(
            "http://127.0.0.1:1".into(),
            " \t\n ".into(),
        );
        let (path, storage) = open_storage();
        seed_graph_inputs(&storage, "http://127.0.0.1:1", "llama3.1:8b");
        save_llm_policy(&path, true, 20);

        let error =
            run_graph_build(&storage, "p1", "r1", "Weekly sync", "job-does-not-exist").unwrap_err();
        assert!(
            error.contains("no_key_configured"),
            "a whitespace LLM key must fail closed before cloud dispatch: {error}"
        );
        let policy_conn = crate::paired_devices_connection_at(&path).unwrap();
        assert_eq!(
            crate::policy::calls_today(&policy_conn, crate::cloud_config::CloudTaskKind::Llm)
                .unwrap(),
            0,
            "an unconfigured LLM provider must not reserve or dispatch a call"
        );

        drop(policy_conn);
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn cloud_graph_build_persists_sanitized_provider_and_effective_run_provenance() {
        let _cloud_seam = LLM_CLOUD_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _cloud_config = clear_test_cloud_config();
        let cloud_endpoint = serve_llm_responses(
            "HTTP/1.1 200 OK",
            vec![format!(
                "{{\"message\":{{\"content\":{}}}}}",
                serde_json::to_string(EXTRACTION_FIXTURE).unwrap()
            )],
        );
        let expected_cloud_endpoint = format!("{cloud_endpoint}/private");
        crate::cloud_executor::set_test_custom_llm_provider(
            format!("{cloud_endpoint}/private?api_key=sentinel"),
            "sentinel-api-key-must-not-persist".into(),
        );
        let (path, storage) = open_storage();
        seed_graph_inputs(&storage, "http://127.0.0.1:1", "llama3.1:8b");
        save_llm_policy(&path, true, 20);

        run_graph_build(&storage, "p1", "r1", "Weekly sync", "job-does-not-exist").unwrap();

        let providers = crate::genesis_adapter::query(
            &storage,
            "model_providers",
            &["id", "label", "runtime_location", "kind", "config_json"],
            vec![crate::genesis_adapter::eq(
                "model_providers",
                "id",
                serde_json::json!("cloud-custom-summary-intent"),
            )],
            1,
        )
        .unwrap();
        assert_eq!(providers.len(), 1);
        assert_eq!(providers[0]["model_providers.label"], "Custom");
        assert_eq!(providers[0]["model_providers.runtime_location"], "cloud");
        assert_eq!(providers[0]["model_providers.kind"], "summary_intent");
        let provider_config = &providers[0]["model_providers.config_json"];
        assert_eq!(
            provider_config["endpoint"], expected_cloud_endpoint,
            "custom endpoint provenance must exclude query secrets"
        );
        assert_eq!(provider_config["model"], "custom-unspecified");
        assert!(!provider_config.to_string().contains("sentinel"));

        let runs = crate::genesis_adapter::query(
            &storage,
            "model_runs",
            &[
                "provider_id",
                "model_name",
                "runtime_location",
                "parameters_json",
            ],
            vec![crate::genesis_adapter::eq(
                "model_runs",
                "recording_id",
                serde_json::json!("r1"),
            )],
            1,
        )
        .unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(
            runs[0]["model_runs.provider_id"],
            "cloud-custom-summary-intent"
        );
        assert_eq!(runs[0]["model_runs.model_name"], "custom-unspecified");
        assert_eq!(runs[0]["model_runs.runtime_location"], "cloud");
        assert_eq!(
            runs[0]["model_runs.parameters_json"]["endpoint"],
            expected_cloud_endpoint
        );
        assert!(
            !runs[0].to_string().contains("sentinel"),
            "model run provenance must not contain the cloud key"
        );

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn cloud_graph_error_does_not_persist_provenance_or_leak_key() {
        let _cloud_seam = LLM_CLOUD_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let _cloud_config = clear_test_cloud_config();
        let key = "sentinel-cloud-error-api-key";
        let cloud_endpoint = serve_llm_responses(
            "HTTP/1.1 401 Unauthorized",
            vec![format!("authorization: Bearer {key}; x-api-key: {key}")],
        );
        crate::cloud_executor::set_test_custom_llm_provider(cloud_endpoint, key.to_string());
        let (path, storage) = open_storage();
        seed_graph_inputs(&storage, "http://127.0.0.1:1", "llama3.1:8b");
        save_llm_policy(&path, true, 20);

        let error =
            run_graph_build(&storage, "p1", "r1", "Weekly sync", "job-does-not-exist").unwrap_err();
        assert!(
            !error.contains(key),
            "cloud key leaked into graph error: {error}"
        );
        assert!(!error.to_ascii_lowercase().contains("authorization"));
        assert!(!error.to_ascii_lowercase().contains("x-api-key"));

        let cloud_providers = crate::genesis_adapter::query(
            &storage,
            "model_providers",
            &["id"],
            vec![crate::genesis_adapter::eq(
                "model_providers",
                "id",
                serde_json::json!("cloud-custom-summary-intent"),
            )],
            1,
        )
        .unwrap();
        assert!(cloud_providers.is_empty());
        let runs = crate::genesis_adapter::query(
            &storage,
            "model_runs",
            &["id"],
            vec![crate::genesis_adapter::eq(
                "model_runs",
                "recording_id",
                serde_json::json!("r1"),
            )],
            1,
        )
        .unwrap();
        assert!(runs.is_empty());

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    /// The tier-3 cloud fallback decides whether to retry in the cloud by
    /// matching on `call_llm`'s error *text*, so the two must not drift
    /// apart. Pins both directions from the producing side: an unreachable
    /// Ollama has to be recognised as a connection failure, and a reachable
    /// Ollama that answers badly must NOT be — otherwise a genuine bug would
    /// get silently masked by a cloud retry.
    #[test]
    fn call_llm_error_text_matches_what_the_cloud_fallback_keys_on() {
        // Nothing listens on TCP port 1 — a deterministic, immediate
        // connection refusal rather than a real network round-trip.
        let unreachable = call_llm("http://127.0.0.1:1", "llama3.1:8b", "prompt")
            .expect_err("port 1 must refuse the connection");
        assert!(
            crate::cloud_executor::is_connection_error(&unreachable),
            "an unreachable Ollama must be recognised as a connection failure: {unreachable}",
        );
        assert!(
            unreachable.contains("ollama pull"),
            "an unreachable Ollama must tell the user how to set it up: {unreachable}",
        );
        assert_eq!(
            crate::job_engine::classify(&unreachable).code,
            "provider_unavailable",
            "the setup hint must not change retry classification",
        );

        // A reachable endpoint that answers 500: a real bug, not a missing
        // Ollama.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = std::io::Read::read(&mut stream, &mut buf);
                let _ = std::io::Write::write_all(
                    &mut stream,
                    b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n",
                );
            }
        });
        let bad_response = call_llm(&format!("http://{addr}"), "llama3.1:8b", "prompt")
            .expect_err("a 500 must fail the call");
        assert!(
            !crate::cloud_executor::is_connection_error(&bad_response),
            "a bad response must NOT be treated as a connection failure: {bad_response}",
        );
    }

    /// Answers one request on a loopback port with `response`, and reports
    /// through the flag whether any request arrived at all.
    fn serve_once_recording(
        response: String,
    ) -> (String, std::sync::Arc<std::sync::atomic::AtomicBool>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let reached = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = reached.clone();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
                let mut buf = [0u8; 8192];
                let _ = std::io::Read::read(&mut stream, &mut buf);
                let _ = std::io::Write::write_all(&mut stream, response.as_bytes());
            }
        });
        (format!("http://{addr}"), reached)
    }

    fn redirect_to(location: &str) -> String {
        format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    fn ok_json(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    /// The endpoint check only looks at the configured address. Whatever
    /// listens there could answer `307` with another host in `Location`, and
    /// a client that follows it re-sends the prompt — the transcript — to
    /// that host. The second listener stands in for "somewhere else": it must
    /// never be contacted.
    #[test]
    fn a_prompt_over_the_context_window_is_named_as_such() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0u8; 65536]);
            let body = r#"{"error":"request (14059 tokens) exceeds the available context size (8192 tokens), try increasing it"}"#;
            let _ = write!(
                stream,
                "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        });
        let error = call_llm(&endpoint, "llama3.1:8b", "prompt").unwrap_err();
        assert!(error.contains("เกินขนาด context"), "{error}");
        assert!(!error.contains("LLM endpoint unreachable"), "{error}");
    }

    #[test]
    fn call_llm_does_not_follow_a_redirect_away_from_the_endpoint() {
        let (elsewhere, elsewhere_reached) =
            serve_once_recording(ok_json(r#"{"message":{"content":"{}"}}"#));
        let (endpoint, _) = serve_once_recording(redirect_to(&format!("{elsewhere}/api/chat")));

        let result = call_llm(&endpoint, "llama3.1:8b", "the transcript");

        assert!(
            !elsewhere_reached.load(std::sync::atomic::Ordering::SeqCst),
            "the prompt was re-sent to the redirect target",
        );
        let error = result.expect_err("a redirect is not an answer");
        assert!(
            !crate::cloud_executor::is_connection_error(&error),
            "a redirect must not read as an unreachable endpoint, or the cloud fallback would take the transcript: {error}",
        );
    }

    /// Same rule for the model lookup, which is the first request made to the
    /// endpoint: a redirected `/api/tags` must not decide the model.
    #[test]
    fn resolve_available_model_does_not_follow_a_redirect() {
        let (elsewhere, elsewhere_reached) =
            serve_once_recording(ok_json(r#"{"models":[{"name":"from-elsewhere:1"}]}"#));
        let (endpoint, _) = serve_once_recording(redirect_to(&format!("{elsewhere}/api/tags")));

        let resolved = resolve_available_model(&endpoint, "llama3.1:8b".to_string());

        assert!(
            !elsewhere_reached.load(std::sync::atomic::Ordering::SeqCst),
            "the model lookup followed the redirect",
        );
        assert_eq!(resolved, "llama3.1:8b");
    }

    /// Third case of the same contract, split out because `call_llm`'s
    /// production timeout is 600s and no test may wait that out.
    ///
    /// A slow-but-reachable Ollama is NOT an unreachable one. Before the fix
    /// both conditions produced the same "LLM endpoint unreachable" text, so a
    /// busy local model silently shipped the user's transcript to a cloud
    /// provider. This drives the *production* mapping helper
    /// (`send_error_message`, which `call_llm` uses verbatim) with two real
    /// `reqwest::Error`s — one refused connection, one genuine client timeout
    /// against a server that accepts and then says nothing — and asserts they
    /// classify differently. Nothing here is a restatement of the mapping: the
    /// errors and the mapping are both the real ones, only the client's 1s
    /// timeout is test-local.
    #[test]
    fn a_slow_but_reachable_endpoint_is_a_timeout_not_a_connection_failure() {
        let client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(1))
            .build()
            .unwrap();

        // Accepts the connection, reads the request, then holds the socket
        // open without answering until well past the client's 1s deadline.
        // Holding it (rather than dropping it) is what makes this a timeout
        // instead of a connection reset.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = std::io::Read::read(&mut stream, &mut buf);
                std::thread::sleep(std::time::Duration::from_secs(5));
            }
        });

        let endpoint = format!("http://{addr}");
        let timeout_error = client
            .post(format!("{endpoint}/api/chat"))
            .json(&serde_json::json!({"model": "llama3.1:8b", "messages": []}))
            .send()
            .expect_err("a server that never answers must time the client out");
        assert!(
            timeout_error.is_timeout(),
            "sanity: reqwest must actually report this as a timeout, else the \
             distinction the fix relies on does not exist: {timeout_error}",
        );
        let timed_out = send_error_message(&endpoint, &timeout_error);
        assert!(
            timed_out.contains("LLM endpoint timed out"),
            "a timeout must say so: {timed_out}",
        );
        assert!(
            !crate::cloud_executor::is_connection_error(&timed_out),
            "a slow but reachable Ollama must NOT trigger the cloud fallback: {timed_out}",
        );

        // Same helper, same call site, genuinely refused connection: still
        // classified as unreachable. Proves the split did not break the case
        // the fallback exists for.
        // Deliberately a much longer deadline than the timeout half above.
        // On Windows a loopback connect to a closed port does not surface the
        // refusal instantly (the stack retransmits the SYN first), so a 1s
        // budget races it and reqwest reports the client deadline instead of
        // the refusal — measured on this host. 30s is far past that race and
        // still nowhere near call_llm's 600s; if a host ever exceeded it the
        // test fails loudly rather than quietly asserting the wrong thing.
        let refusing_client = reqwest::blocking::Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .unwrap();
        let refused_error = refusing_client
            .post("http://127.0.0.1:1/api/chat")
            .json(&serde_json::json!({"model": "llama3.1:8b", "messages": []}))
            .send()
            .expect_err("port 1 must refuse the connection");
        assert!(
            !refused_error.is_timeout(),
            "sanity: a refused connection is not a timeout: {refused_error}",
        );
        let unreachable = send_error_message("http://127.0.0.1:1", &refused_error);
        assert!(
            crate::cloud_executor::is_connection_error(&unreachable),
            "a genuinely unreachable Ollama must still be recognised: {unreachable}",
        );
    }

    /// Spawns a one-shot HTTP server that answers any request with `body` as
    /// a 200 JSON response, and returns its `http://host:port` endpoint.
    /// Enough for `resolve_available_model`, which only ever calls
    /// `GET /api/tags` once.
    fn serve_json_once(body: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = std::io::Read::read(&mut stream, &mut buf);
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = std::io::Write::write_all(&mut stream, response.as_bytes());
            }
        });
        format!("http://{addr}")
    }

    /// The bug this pins: an Ollama install commonly carries an
    /// embedding-only model (`bge-m3`, installed for RAG) listed before any
    /// chat model in `/api/tags`. Before this fix, falling back from a
    /// missing configured model picked whatever tag came first — that
    /// embedding model — and every summary call then failed with
    /// `/api/chat`'s 400 `"bge-m3:latest" does not support chat` (seen on
    /// the owner's machine via `live_smoke`, 2026-09-16). The fallback must
    /// skip it and land on the chat-capable model instead.
    #[test]
    fn resolve_available_model_skips_embedding_only_models() {
        let endpoint = serve_json_once(
            r#"{"models":[
                {"name":"bge-m3:latest","capabilities":["embedding"]},
                {"name":"qwen3.5:9b","capabilities":["completion","tools"]}
            ]}"#,
        );
        let resolved = resolve_available_model(&endpoint, "llama3.1:8b".to_string());
        assert_eq!(
            resolved, "qwen3.5:9b",
            "must skip the embedding-only tag and pick the chat-capable one",
        );
    }

    /// A model with no `capabilities` field at all (Ollama servers older
    /// than the field) must not be treated as unusable — the check is
    /// skip-if-known-embedding-only, not require-completion.
    #[test]
    fn resolve_available_model_treats_missing_capabilities_as_usable() {
        let endpoint = serve_json_once(r#"{"models":[{"name":"llama2:7b"}]}"#);
        let resolved = resolve_available_model(&endpoint, "llama3.1:8b".to_string());
        assert_eq!(resolved, "llama2:7b");
    }

    /// If every installed model is embedding-only there is nothing safe to
    /// fall back to; keep the configured name so the caller's error names
    /// the model the user actually asked for instead of one it never chose.
    #[test]
    fn resolve_available_model_keeps_configured_when_nothing_can_chat() {
        let endpoint = serve_json_once(
            r#"{"models":[{"name":"bge-m3:latest","capabilities":["embedding"]}]}"#,
        );
        let resolved = resolve_available_model(&endpoint, "llama3.1:8b".to_string());
        assert_eq!(resolved, "llama3.1:8b");
    }

    /// The configured model being installed is still the fast path, even
    /// when it is not first in the list and earlier entries are
    /// embedding-only.
    #[test]
    fn resolve_available_model_keeps_configured_when_present() {
        let endpoint = serve_json_once(
            r#"{"models":[
                {"name":"bge-m3:latest","capabilities":["embedding"]},
                {"name":"llama3.1:8b","capabilities":["completion"]}
            ]}"#,
        );
        let resolved = resolve_available_model(&endpoint, "llama3.1:8b".to_string());
        assert_eq!(resolved, "llama3.1:8b");
    }
}
