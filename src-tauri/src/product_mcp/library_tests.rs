//! Tests for the MCP-05 library reads. Names map to the security rules in
//! `docs/plans/2026-12-03-product-mcp-05-read-tools.md`.

use super::super::{
    dispatch, job_list_scan_probe, required_scopes, seal_list_cursor, sha256, tool_definition,
    tools_list, validate_arguments, Grant, JobEngine, LIBRARY_READ_TOOLS,
    MAX_JOB_SCAN_ROWS_PER_REQUEST, RECORDING_CURSOR_PURPOSE,
};
use super::*;
use crate::product_mcp_transport::{GrantIdentity, ParsedRequest};
use genesis_block_native::{OpenOptions, RelationalRowMutation, Storage};
use std::sync::{Arc, Mutex};

const CONTRACT: &str = include_str!("../../../contracts/product-mcp-v2.yaml");
const T: &str = "2026-12-03T00:00:00Z";
const SECRET_PATH: &str = "C:/Users/secret-owner/FUNG/audio/canonical.wav";

fn open_storage() -> (tempfile::TempDir, Arc<Storage>) {
    let directory = tempfile::tempdir().expect("temporary Genesis directory");
    let storage = Storage::open(OpenOptions {
        path: directory.path().display().to_string(),
        page_cache_mb: Some(16),
        read_only: Some(false),
        vector_dim: Some(4),
        retention: None,
    })
    .expect("open Genesis storage");
    genesis_adapter::install(&storage).expect("install current FUNG schema");
    (directory, Arc::new(storage))
}

fn grant(id: &str, projects: &[&str]) -> Grant {
    Grant {
        id: id.into(),
        client_name: "test".into(),
        client_version: None,
        workspace_id: "workspace-test".into(),
        scopes: vec!["workspace.read".into()],
        project_scope: projects.iter().map(|id| id.to_string()).collect(),
        all_projects: false,
        credential_account: "account".into(),
        active: true,
        expires_at: None,
        created_at: T.into(),
    }
}

fn commit(storage: &Storage, rows: Vec<RelationalRowMutation>) {
    for chunk in rows.chunks(1000) {
        genesis_adapter::commit_rows(storage, chunk.to_vec()).unwrap();
    }
}

fn project_row(id: &str) -> RelationalRowMutation {
    genesis_adapter::upsert(
        "projects",
        json!({
            "id":id,"name":format!("name of {id}"),"storage_path":format!("{SECRET_PATH}/{id}"),
            "created_at":T,"updated_at":T
        }),
    )
}

fn recording_row(id: &str, project_id: &str) -> RelationalRowMutation {
    genesis_adapter::upsert(
        "recordings",
        json!({
            "id":id,"project_id":project_id,"source":"import",
            "input_path":format!("{SECRET_PATH}.input"),
            "canonical_audio_path":SECRET_PATH,"status":"completed","duration_ms":61_000,
            "created_at":T,"updated_at":T
        }),
    )
}

fn speaker_row(id: &str, project_id: &str, label: &str) -> RelationalRowMutation {
    genesis_adapter::upsert(
        "speakers",
        json!({
            "id":id,"project_id":project_id,"key":id,"display_name":label,
            "confidence":null,"created_at":T,"updated_at":T
        }),
    )
}

fn segment_row(
    id: &str,
    project_id: &str,
    recording_id: &str,
    speaker_id: Option<&str>,
    start_ms: i64,
) -> RelationalRowMutation {
    genesis_adapter::upsert(
        "transcript_segments",
        json!({
            "id":id,"project_id":project_id,"recording_id":recording_id,
            "speaker_id":speaker_id,"start_ms":start_ms,"end_ms":start_ms + 900,
            "text":format!("words of {id}"),"confidence":0.5,
            "created_at":T,"updated_at":T
        }),
    )
}

/// Projects `project-a`, `project-b` and `project-hidden`, each with one
/// recording and two segments, plus speakers.
fn library_fixture() -> (tempfile::TempDir, Arc<Storage>) {
    let (directory, storage) = open_storage();
    let mut rows = Vec::new();
    for project in ["project-a", "project-b", "project-hidden"] {
        rows.push(project_row(project));
    }
    rows.extend([
        recording_row("rec-a1", "project-a"),
        recording_row("rec-a2", "project-a"),
        recording_row("rec-b1", "project-b"),
        recording_row("rec-hidden", "project-hidden"),
        speaker_row("spk-a-1", "project-a", "Speaker 1"),
        speaker_row("spk-hidden", "project-hidden", "Hidden Speaker"),
    ]);
    commit(&storage, rows);
    commit(
        &storage,
        vec![
            segment_row("seg-a1-0", "project-a", "rec-a1", Some("spk-a-1"), 0),
            segment_row("seg-a1-1", "project-a", "rec-a1", None, 1000),
            // A segment that points at another project's speaker row must not
            // borrow that label.
            segment_row("seg-a1-2", "project-a", "rec-a1", Some("spk-hidden"), 2000),
            segment_row("seg-a2-0", "project-a", "rec-a2", None, 0),
            segment_row(
                "seg-hidden-0",
                "project-hidden",
                "rec-hidden",
                Some("spk-hidden"),
                0,
            ),
        ],
    );
    (directory, storage)
}

fn ids(page: &Value, key: &str) -> Vec<String> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item[key].as_str().unwrap().to_owned())
        .collect()
}

/// Walks every page; returns the ids and the rows each call read.
fn walk(
    read: impl Fn(&Value) -> Result<Value, Value>,
    base: Value,
    key: &str,
) -> (Vec<String>, Vec<usize>) {
    let mut collected = Vec::new();
    let mut reads = Vec::new();
    let mut arguments = base;
    job_list_scan_probe::take();
    loop {
        let page = read(&arguments).unwrap();
        reads.push(job_list_scan_probe::take());
        collected.extend(ids(&page, key));
        match page["next_cursor"].as_str() {
            Some(cursor) => arguments["cursor"] = json!(cursor),
            None => return (collected, reads),
        }
    }
}

/// Minimal JSON Schema check for the subset the contract uses: object with
/// required/properties/additionalProperties=false, array items, and scalar
/// type unions.
fn conforms(value: &Value, schema: &Value) -> Result<(), String> {
    let types: Vec<&str> = match &schema["type"] {
        Value::String(single) => vec![single.as_str()],
        Value::Array(many) => many.iter().filter_map(Value::as_str).collect(),
        _ => return Err(format!("schema without type: {schema}")),
    };
    let type_ok = types.iter().any(|kind| match *kind {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => false,
    });
    if !type_ok {
        return Err(format!("{value} is not {types:?}"));
    }
    if let Some(object) = value.as_object() {
        for key in schema["required"].as_array().into_iter().flatten() {
            let key = key.as_str().unwrap();
            if !object.contains_key(key) {
                return Err(format!("missing required {key}"));
            }
        }
        for (key, child) in object {
            match schema["properties"].get(key) {
                Some(child_schema) => conforms(child, child_schema)?,
                None if schema["additionalProperties"] == json!(false) => {
                    return Err(format!("unexpected property {key}"))
                }
                None => {}
            }
        }
    }
    if let Some(items) = value.as_array() {
        for item in items {
            conforms(item, &schema["items"])?;
        }
    }
    Ok(())
}

fn assert_conforms(name: &str, value: &Value) {
    let schema = tool_definition(name)["outputSchema"].clone();
    conforms(value, &schema).unwrap_or_else(|error| panic!("{name}: {error}\n{value}"));
}

#[test]
fn project_list_returns_only_granted_projects_without_paths() {
    let (_directory, storage) = library_fixture();
    // `project-ghost` is granted but was never stored: it is simply absent.
    let scoped = grant("g", &["project-b", "project-a", "project-ghost"]);
    let page = list_projects(&storage, &scoped, &json!({})).unwrap();
    assert_conforms("fung.project.list", &page);
    assert_eq!(ids(&page, "project_id"), ["project-a", "project-b"]);
    assert_eq!(page["items"][0]["name"], "name of project-a");
    assert!(page["next_cursor"].is_null());
    let text = page.to_string();
    for leak in ["project-hidden", "storage_path", "secret-owner", "C:/"] {
        assert!(!text.contains(leak), "project list leaks {leak}: {text}");
    }

    let everything = Grant {
        all_projects: true,
        project_scope: vec![],
        ..scoped.clone()
    };
    let all = list_projects(&storage, &everything, &json!({})).unwrap();
    assert_eq!(
        ids(&all, "project_id"),
        ["project-a", "project-b", "project-hidden"]
    );

    let empty = grant("g-empty", &[]);
    assert_eq!(
        list_projects(&storage, &empty, &json!({})).unwrap(),
        json!({"items":[],"next_cursor":null})
    );
}

#[test]
fn recording_list_filters_by_grant_and_project_without_paths() {
    let (_directory, storage) = library_fixture();
    let scoped = grant("g", &["project-a", "project-b"]);
    let all = list_recordings(&storage, &scoped, &json!({})).unwrap();
    assert_conforms("fung.recording.list", &all);
    assert_eq!(ids(&all, "recording_id"), ["rec-a1", "rec-a2", "rec-b1"]);
    assert_eq!(
        all["items"][0],
        json!({
            "recording_id":"rec-a1","project_id":"project-a","source":"import",
            "status":"completed","duration_ms":61_000,"created_at":T,"updated_at":T
        })
    );
    let filtered = list_recordings(&storage, &scoped, &json!({"project_id":"project-b"})).unwrap();
    assert_eq!(ids(&filtered, "recording_id"), ["rec-b1"]);
    let text = all.to_string();
    for leak in [
        "rec-hidden",
        "secret-owner",
        "canonical",
        "input_path",
        "C:/",
    ] {
        assert!(!text.contains(leak), "recording list leaks {leak}: {text}");
    }
}

#[test]
fn transcript_get_returns_anonymous_display_name_labels() {
    let (_directory, storage) = library_fixture();
    let scoped = grant("g", &["project-a"]);
    let page = get_transcript(&storage, &scoped, &json!({"recording_id":"rec-a1"})).unwrap();
    assert_conforms("fung.transcript.get", &page);
    assert_eq!(page["recording_id"], "rec-a1");
    assert_eq!(page["project_id"], "project-a");
    assert_eq!(page["recording_status"], "completed");
    assert!(page["next_cursor"].is_null());
    assert_eq!(
        page["items"],
        json!([
            {"segment_id":"seg-a1-0","start_ms":0,"end_ms":900,"text":"words of seg-a1-0",
             "speaker_id":"spk-a-1","speaker_label":"Speaker 1","confidence":0.5},
            {"segment_id":"seg-a1-1","start_ms":1000,"end_ms":1900,"text":"words of seg-a1-1",
             "speaker_id":null,"speaker_label":null,"confidence":0.5},
            {"segment_id":"seg-a1-2","start_ms":2000,"end_ms":2900,"text":"words of seg-a1-2",
             "speaker_id":null,"speaker_label":null,"confidence":0.5}
        ])
    );
    let text = page.to_string();
    for leak in [
        "Hidden Speaker",
        "spk-hidden",
        "seg-a2-0",
        "seg-hidden",
        "secret-owner",
    ] {
        assert!(!text.contains(leak), "transcript leaks {leak}: {text}");
    }
}

#[test]
fn transcript_never_returns_confirmed_person_names() {
    let (fixture, scope_b, first, _second) = genesis_adapter::tests::two_speaker_fixture();
    let bob = genesis_adapter::tests::fixture_profile(&fixture, &"b".repeat(32), "Bob", "active");
    let scope = &fixture.scope;
    let scoped = grant("g", &[scope.project_id.as_str()]);

    let read = |recording_id: &str| {
        let page = get_transcript(
            &fixture.storage,
            &scoped,
            &json!({"recording_id":recording_id,"page_size":100}),
        )
        .unwrap();
        assert_conforms("fung.transcript.get", &page);
        page
    };
    let labels = |page: &Value| {
        page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| {
                (
                    item["segment_id"].as_str().unwrap().to_owned(),
                    item["speaker_label"].clone(),
                )
            })
            .filter(|(id, _)| id.starts_with("seg-"))
            .collect::<std::collections::BTreeMap<_, _>>()
    };

    // Default path: no link exists, labels are the diarized display names.
    let before = read(&scope.recording_id);
    let expected = labels(&before);
    assert_eq!(expected["seg-a0"], "Speaker 1");
    assert_eq!(expected["seg-a1"], "Speaker 2");
    assert_eq!(expected["seg-a2"], "Speaker 1");

    // A confirmed link to a named person now exists, and the named export
    // path would resolve it.
    genesis_adapter::tests::propose_and_confirm(&fixture, scope, &first, &bob);
    let resolved = genesis_adapter::resolve_confirmed_speaker_names_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &scope.project_id,
        &scope.recording_id,
    )
    .unwrap();
    assert_eq!(resolved[&first].label, "Bob");

    // The MCP read is unchanged and never carries the name.
    let after = read(&scope.recording_id);
    assert_eq!(labels(&after), expected);
    assert_eq!(after, before);
    let other = read(&scope_b.recording_id);
    let lists = [
        after.clone(),
        other,
        list_projects(&fixture.storage, &scoped, &json!({})).unwrap(),
        list_recordings(&fixture.storage, &scoped, &json!({})).unwrap(),
    ];
    for value in lists {
        let text = value.to_string();
        for leak in ["Bob", "profile:", "identity-link", "person"] {
            assert!(!text.contains(leak), "MCP read leaks {leak}: {text}");
        }
    }
    genesis_adapter::tests::cleanup_fixture(fixture);
}

#[test]
fn missing_and_hidden_objects_return_identical_errors() {
    // The same ids, once stored in a project outside the grant and once never
    // stored, must give byte-identical errors, with or without a cursor.
    let (_hidden_dir, hidden_store) = open_storage();
    commit(
        &hidden_store,
        vec![
            project_row("project-a"),
            project_row("project-x"),
            recording_row("rec-x", "project-x"),
        ],
    );
    commit(
        &hidden_store,
        vec![segment_row("seg-x", "project-x", "rec-x", None, 0)],
    );
    let (_empty_dir, empty_store) = open_storage();
    commit(&empty_store, vec![project_row("project-a")]);

    let outside = grant("g", &["project-a"]);
    // In the empty store this grant even names project-x: granted but absent.
    let granted_missing = grant("g", &["project-a", "project-x"]);
    let garbage_cursor = json!("bm90LWEtY3Vyc29y");

    let mut errors = Vec::new();
    for (storage, who) in [
        (&hidden_store, &outside),
        (&empty_store, &outside),
        (&empty_store, &granted_missing),
    ] {
        for cursor in [Value::Null, garbage_cursor.clone()] {
            let recordings = list_recordings(
                storage,
                who,
                &json!({"project_id":"project-x","cursor":cursor}),
            )
            .unwrap_err();
            let transcript = get_transcript(
                storage,
                who,
                &json!({"recording_id":"rec-x","cursor":cursor}),
            )
            .unwrap_err();
            errors.push((recordings, transcript));
        }
    }
    let (recording_error, transcript_error) = &errors[0];
    assert_eq!(
        *recording_error,
        json!({"code":"resource.not_found","message":"Project was not found","retryable":false,"resource_id":"project-x"})
    );
    assert_eq!(
        *transcript_error,
        json!({"code":"resource.not_found","message":"Recording was not found","retryable":false,"resource_id":"rec-x"})
    );
    assert!(errors.iter().all(|pair| pair == &errors[0]), "{errors:?}");

    // Hidden rows add nothing to visible lists either: no counts, no ids.
    for storage in [&hidden_store, &empty_store] {
        assert_eq!(
            list_recordings(storage, &outside, &json!({})).unwrap(),
            json!({"items":[],"next_cursor":null})
        );
        assert_eq!(
            ids(
                &list_projects(storage, &outside, &json!({})).unwrap(),
                "project_id"
            ),
            ["project-a"]
        );
    }
}

#[test]
fn library_cursors_are_sealed_and_bound_to_tool_grant_and_filter() {
    use base64::Engine;
    let (_directory, storage) = library_fixture();
    let rows = (0..5)
        .map(|index| {
            segment_row(
                &format!("seg-a1-z{index}"),
                "project-a",
                "rec-a1",
                None,
                10_000 + index,
            )
        })
        .collect();
    commit(&storage, rows);
    let scoped = grant("g", &["project-a"]);
    let other = grant("g-other", &["project-a"]);

    let first = get_transcript(
        &storage,
        &scoped,
        &json!({"recording_id":"rec-a1","page_size":2}),
    )
    .unwrap();
    let cursor = first["next_cursor"].as_str().unwrap().to_owned();
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(&cursor)
        .unwrap();
    for needle in ["seg-", "rec-a1", "last_scanned_id", "project-a"] {
        assert!(
            !bytes.windows(needle.len()).any(|w| w == needle.as_bytes()),
            "cursor bytes reveal {needle}"
        );
    }
    let recording_cursor = seal_list_cursor(
        RECORDING_CURSOR_PURPOSE,
        "g",
        Some("project-a"),
        Some("rec-a1"),
    )
    .unwrap();
    let mut tampered = bytes.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 1;
    let tampered = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(tampered);
    for (who, arguments) in [
        // Another grant.
        (&other, json!({"recording_id":"rec-a1","cursor":cursor})),
        // Another recording in the same visible project.
        (&scoped, json!({"recording_id":"rec-a2","cursor":cursor})),
        // A cursor issued by another tool.
        (
            &scoped,
            json!({"recording_id":"rec-a1","cursor":recording_cursor}),
        ),
        (&scoped, json!({"recording_id":"rec-a1","cursor":tampered})),
    ] {
        let error = get_transcript(&storage, who, &arguments).unwrap_err();
        assert_eq!(
            error,
            json!({"code":"validation.failed","message":"cursor is invalid","retryable":false}),
            "{arguments}"
        );
    }
    // The same cursor on the recording list, or on the project list, fails.
    for result in [
        list_recordings(&storage, &scoped, &json!({"cursor":cursor})),
        list_recordings(
            &storage,
            &scoped,
            &json!({"project_id":"project-a","cursor":cursor}),
        ),
        list_projects(&storage, &scoped, &json!({"cursor":cursor})),
    ] {
        assert_eq!(result.unwrap_err()["message"], "cursor is invalid");
    }
    // The recording-list cursor works only with its own filter.
    assert!(list_recordings(
        &storage,
        &scoped,
        &json!({"project_id":"project-a","cursor":recording_cursor})
    )
    .is_ok());
    assert!(list_recordings(&storage, &scoped, &json!({"cursor":recording_cursor})).is_err());
}

#[test]
fn transcript_pages_cover_every_segment_once_with_bounded_reads() {
    let (_directory, storage) = library_fixture();
    let mut rows = Vec::new();
    let mut expected = vec![
        "seg-a1-0".to_owned(),
        "seg-a1-1".to_owned(),
        "seg-a1-2".to_owned(),
    ];
    for index in 0..250 {
        let id = format!("seg-a1-p{index:03}");
        rows.push(segment_row(
            &id,
            "project-a",
            "rec-a1",
            Some("spk-a-1"),
            index,
        ));
        expected.push(id);
        // Interleave another recording's and a hidden project's segments.
        rows.push(segment_row(
            &format!("seg-a1-q{index:03}-other"),
            "project-a",
            "rec-a2",
            None,
            index,
        ));
        rows.push(segment_row(
            &format!("seg-a1-r{index:03}-hidden"),
            "project-hidden",
            "rec-hidden",
            None,
            index,
        ));
    }
    commit(&storage, rows);
    expected.sort();
    let scoped = grant("g", &["project-a"]);
    let (listed, reads) = walk(
        |arguments| get_transcript(&storage, &scoped, arguments),
        json!({"recording_id":"rec-a1","page_size":100}),
        "segment_id",
    );
    assert_eq!(listed, expected, "every segment once, in segment_id order");
    assert!(
        reads
            .iter()
            .all(|&rows| rows <= MAX_JOB_SCAN_ROWS_PER_REQUEST as usize + 1),
        "{reads:?}"
    );
}

#[test]
fn transcript_pages_respect_the_byte_budget_and_cap_huge_segments() {
    let (_directory, storage) = library_fixture();
    let big = "x".repeat(MAX_SEGMENT_TEXT_BYTES * 3);
    let rows: Vec<_> = (0..12)
        .map(|index| {
            genesis_adapter::upsert(
                "transcript_segments",
                json!({
                    "id":format!("seg-big-{index:02}"),"project_id":"project-a",
                    "recording_id":"rec-a1","speaker_id":null,
                    "start_ms":index,"end_ms":index + 900,"text":big,
                    "confidence":0.5,"created_at":T,"updated_at":T
                }),
            )
        })
        .collect();
    commit(&storage, rows);
    let scoped = grant("g", &["project-a"]);
    let page = get_transcript(
        &storage,
        &scoped,
        &json!({"recording_id":"rec-a1","page_size":100}),
    )
    .expect("page");
    let encoded = page.to_string().len();
    assert!(encoded < 400 * 1024, "page of {encoded} bytes is too large");
    let items = page["items"].as_array().unwrap();
    assert!(items.len() < 12 && !items.is_empty());
    assert!(
        page["next_cursor"].is_string(),
        "remaining segments need a cursor"
    );
    let text = items.last().unwrap()["text"].as_str().unwrap();
    assert!(text.ends_with("…[truncated]"));
    assert!(text.len() <= MAX_SEGMENT_TEXT_BYTES + 32);
}

#[test]
fn library_reads_are_bounded_per_call_and_count_hidden_rows() {
    let (_directory, storage) = library_fixture();
    let hidden = (0..MAX_JOB_SCAN_ROWS_PER_REQUEST + 50)
        .map(|index| recording_row(&format!("rec-0-hidden-{index:05}"), "project-hidden"))
        .collect();
    commit(&storage, hidden);
    commit(&storage, vec![recording_row("rec-z-visible", "project-a")]);
    let scoped = grant("g", &["project-a"]);

    let (listed, reads) = walk(
        |arguments| list_recordings(&storage, &scoped, arguments),
        json!({"project_id":"project-a","page_size":10}),
        "recording_id",
    );
    assert_eq!(listed, ["rec-a1", "rec-a2", "rec-z-visible"]);
    assert!(
        reads
            .iter()
            .all(|&rows| rows <= MAX_JOB_SCAN_ROWS_PER_REQUEST as usize + 1),
        "{reads:?}"
    );
    // The hidden block forces at least one short page with a cursor.
    assert!(reads.len() >= 2, "{reads:?}");

    let hidden_segments = (0..MAX_JOB_SCAN_ROWS_PER_REQUEST + 5)
        .map(|index| {
            segment_row(
                &format!("seg-0-hidden-{index:05}"),
                "project-hidden",
                "rec-hidden",
                None,
                0,
            )
        })
        .collect();
    commit(&storage, hidden_segments);
    job_list_scan_probe::take();
    let first = get_transcript(
        &storage,
        &scoped,
        &json!({"recording_id":"rec-a1","page_size":100}),
    )
    .unwrap();
    assert_eq!(
        job_list_scan_probe::take(),
        MAX_JOB_SCAN_ROWS_PER_REQUEST as usize + 1
    );
    assert_eq!(first["items"], json!([]));
    assert!(first["next_cursor"].is_string());
}

#[test]
fn library_page_size_bounds_and_default() {
    let (_directory, storage) = open_storage();
    let projects = (0..120)
        .map(|index| format!("p-{index:03}"))
        .collect::<Vec<_>>();
    commit(
        &storage,
        projects.iter().map(|id| project_row(id)).collect(),
    );
    let refs = projects.iter().map(String::as_str).collect::<Vec<_>>();
    let scoped = grant("g", &refs);
    for page_size in [0, 101, 1_000] {
        let arguments = json!({"page_size":page_size});
        assert!(validate_arguments("fung.project.list", &arguments).is_err());
        assert_eq!(
            list_projects(&storage, &scoped, &arguments).unwrap_err()["code"],
            "validation.failed"
        );
    }
    let default = list_projects(&storage, &scoped, &json!({})).unwrap();
    assert_eq!(ids(&default, "project_id"), projects[..20]);
    let maximum = list_projects(&storage, &scoped, &json!({"page_size":100})).unwrap();
    assert_eq!(ids(&maximum, "project_id"), projects[..100]);
    let (all, _) = walk(
        |arguments| list_projects(&storage, &scoped, arguments),
        json!({"page_size":7}),
        "project_id",
    );
    assert_eq!(all, projects);

    assert!(validate_arguments("fung.transcript.get", &json!({})).is_err());
    assert!(validate_arguments("fung.transcript.get", &json!({"recording_id":" "})).is_err());
    assert!(validate_arguments(
        "fung.recording.list",
        &json!({"project_id":"p","extra":true})
    )
    .is_err());
    assert!(validate_arguments("fung.project.list", &json!({"project_id":"p"})).is_err());
}

/// The contract's MCP-05 tool entries keep schemas as single-line JSON so
/// that this test can compare them with what `tools/list` serves.
fn contract_tool(name: &str) -> std::collections::BTreeMap<String, Value> {
    let start = CONTRACT.find("\n  MCP-05:\n").expect("MCP-05 family");
    let end = CONTRACT[start..]
        .find("\n  MCP-06:\n")
        .expect("MCP-06 family")
        + start;
    let family = &CONTRACT[start..end];
    let marker = format!("- name: \"{name}\"\n");
    let tool_start = family.find(&marker).expect("tool entry") + marker.len();
    let mut fields = std::collections::BTreeMap::new();
    for line in family[tool_start..].lines() {
        let line = line.trim_start();
        if line.starts_with("- name:") || line.starts_with("pending_tools:") {
            break;
        }
        let (key, raw) = line.split_once(": ").expect("key: value");
        fields.insert(
            key.to_owned(),
            serde_json::from_str(raw).unwrap_or_else(|_| json!(raw)),
        );
    }
    fields
}

#[test]
fn library_tool_schemas_match_the_contract() {
    for name in LIBRARY_READ_TOOLS {
        let contract = contract_tool(name);
        let runtime = tool_definition(name);
        for (contract_key, runtime_key) in [
            ("description", "description"),
            ("inputSchema", "inputSchema"),
            ("outputSchema", "outputSchema"),
            ("annotations", "annotations"),
        ] {
            assert_eq!(
                contract[contract_key], runtime[runtime_key],
                "{name} {contract_key}"
            );
        }
        assert_eq!(contract["required_scopes"], json!(required_scopes(name)));
        assert_eq!(contract["project_scope_required"], json!(true));
        assert_eq!(runtime["annotations"]["readOnlyHint"], true);
    }
}

fn library_request(id: u64, name: &str, arguments: Value) -> ParsedRequest {
    ParsedRequest {
        request_id: Some(json!(id)),
        notification: false,
        method: "tools/call".to_owned(),
        params: json!({"name":name,"arguments":arguments}),
        tool_name: Some(name.to_owned()),
        authorization: None,
    }
}

fn insert_grant_row(storage: &Storage, id: &str, scopes: &[&str], projects: &[&str]) {
    genesis_adapter::commit_rows(
        storage,
        vec![genesis_adapter::upsert(
            "product_mcp_grants",
            json!({
                "id": id, "workspace_id": "workspace-test", "client_name": "test-client",
                "client_version": null, "scopes_json": scopes, "project_scope_json": projects,
                "all_projects": false, "token_sha256": sha256(id.as_bytes()),
                "credential_account": format!("product-mcp/{id}"), "active": true,
                "expires_at": null, "created_at": T, "revoked_at": null
            }),
        )],
    )
    .unwrap();
}

#[test]
fn library_tools_are_grant_scoped_through_dispatch_and_audited_without_content() {
    let (_directory, storage) = library_fixture();
    insert_grant_row(&storage, "g-read", &["workspace.read"], &["project-a"]);
    insert_grant_row(&storage, "g-control", &["job.control"], &["project-a"]);
    let jobs = JobEngine::new(Arc::clone(&storage));
    let operations = Mutex::new(());
    let call = |grant_id: &str, name: &str, arguments: Value| {
        let reply = dispatch(
            &storage,
            &jobs,
            "workspace-test",
            &operations,
            &library_request(1, name, arguments),
            &GrantIdentity::new(grant_id).unwrap(),
        );
        assert_eq!(reply.status, 200);
        reply.body.unwrap()["result"].clone()
    };

    let read_grant = super::super::grant_by_id(&storage, "g-read").unwrap();
    let control_grant = super::super::grant_by_id(&storage, "g-control").unwrap();
    let names = |grant: &Grant| {
        tools_list(grant)["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    for name in LIBRARY_READ_TOOLS {
        assert!(names(&read_grant).contains(&name.to_string()));
        assert!(!names(&control_grant).contains(&name.to_string()));
    }

    let ok = call(
        "g-read",
        "fung.transcript.get",
        json!({"recording_id":"rec-a1"}),
    );
    assert!(ok.get("isError").is_none(), "{ok}");
    assert_eq!(
        ok["structuredContent"]["items"][0]["speaker_label"],
        "Speaker 1"
    );

    let hidden = call(
        "g-read",
        "fung.transcript.get",
        json!({"recording_id":"rec-hidden"}),
    );
    let missing = call(
        "g-read",
        "fung.transcript.get",
        json!({"recording_id":"rec-nowhere"}),
    );
    assert_eq!(hidden["isError"], true);
    let error_text = |result: &Value| {
        serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    assert_eq!(error_text(&hidden)["code"], "resource.not_found");
    assert_eq!(
        error_text(&hidden)["message"],
        error_text(&missing)["message"]
    );

    let denied = call("g-control", "fung.project.list", json!({}));
    assert_eq!(error_text(&denied)["code"], "permission.denied");

    // The audit ledger names the recording but never stores transcript text.
    let audit = genesis_adapter::query_all(
        &storage,
        "product_mcp_audit",
        &["tool_name", "outcome", "object_ids_json"],
        vec![],
    )
    .unwrap();
    let ledger = serde_json::to_string(&audit).unwrap();
    assert!(ledger.contains("rec-a1"), "{ledger}");
    for leak in ["words of", "Speaker 1", "secret-owner"] {
        assert!(!ledger.contains(leak), "audit stores {leak}: {ledger}");
    }
}

const SECRET_SUMMARY: &str = "SECRET summary text naming Bob Confirmed";
const SECRET_EXPORT_PATH: &str = "C:/Users/secret-owner/exports/out.srt";

fn summary_row(id: &str, project_id: &str, kind: &str) -> RelationalRowMutation {
    genesis_adapter::upsert(
        "summaries",
        json!({
            "id":id,"project_id":project_id,"kind":kind,"content":SECRET_SUMMARY,
            "evidence_refs_json":[{"segment":"seg-a1-0"}],"model_run_id":"run-secret",
            "created_at":T,"updated_at":T
        }),
    )
}

fn export_row(id: &str, project_id: &str, kind: &str) -> RelationalRowMutation {
    genesis_adapter::upsert(
        "export_artifacts",
        json!({
            "id":id,"project_id":project_id,"kind":kind,"file_path":SECRET_EXPORT_PATH,
            "source_layer_id":"layer-secret","created_at":T
        }),
    )
}

fn metadata_fixture() -> (tempfile::TempDir, Arc<Storage>) {
    let (directory, storage) = library_fixture();
    let mut rows = vec![
        genesis_adapter::upsert(
            "model_providers",
            json!({
                "id":"provider-test","label":"Test","runtime_location":"local","kind":"summary_intent",
                "enabled":true,"config_json":{},"created_at":T,"updated_at":T
            }),
        ),
        genesis_adapter::upsert(
            "model_runs",
            json!({
                "id":"run-secret","recording_id":"rec-a1","provider_id":"provider-test",
                "model_name":"m","task_kind":"summary","runtime_location":"local",
                "input_ref":"i","output_ref":"o","parameters_json":{},"created_at":T
            }),
        ),
    ];
    for project in ["project-a", "project-b", "project-hidden"] {
        rows.push(summary_row(
            &format!("sum-{project}-1"),
            project,
            "whole_story",
        ));
        rows.push(summary_row(
            &format!("sum-{project}-2"),
            project,
            "decisions_actions",
        ));
        rows.push(export_row(&format!("exp-{project}-1"), project, "srt"));
    }
    commit(&storage, rows);
    (directory, storage)
}

#[test]
fn summary_and_export_lists_are_metadata_only_and_grant_scoped() {
    let (_directory, storage) = metadata_fixture();
    let scoped = grant("g", &["project-a", "project-b"]);

    let summaries = list_summaries(&storage, &scoped, &json!({})).unwrap();
    assert_conforms("fung.summary.list", &summaries);
    assert_eq!(
        ids(&summaries, "summary_id"),
        [
            "sum-project-a-1",
            "sum-project-a-2",
            "sum-project-b-1",
            "sum-project-b-2"
        ]
    );
    assert_eq!(
        summaries["items"][0],
        json!({
            "summary_id":"sum-project-a-1","project_id":"project-a",
            "kind":"whole_story","created_at":T,"updated_at":T
        })
    );

    let exports = list_exports(&storage, &scoped, &json!({})).unwrap();
    assert_conforms("fung.export.list", &exports);
    assert_eq!(
        ids(&exports, "artifact_id"),
        ["exp-project-a-1", "exp-project-b-1"]
    );
    assert_eq!(
        exports["items"][0],
        json!({
            "artifact_id":"exp-project-a-1","project_id":"project-a","kind":"srt","created_at":T
        })
    );

    for text in [summaries.to_string(), exports.to_string()] {
        for leak in [
            "project-hidden",
            "SECRET",
            "Bob",
            "run-secret",
            "layer-secret",
            "secret-owner",
            "C:/",
            "file_path",
            "content",
            "evidence",
        ] {
            assert!(!text.contains(leak), "metadata list leaks {leak}: {text}");
        }
    }

    let filtered = list_summaries(&storage, &scoped, &json!({"project_id":"project-b"})).unwrap();
    assert_eq!(
        ids(&filtered, "summary_id"),
        ["sum-project-b-1", "sum-project-b-2"]
    );
    let empty = list_exports(&storage, &grant("g-empty", &[]), &json!({})).unwrap();
    assert_eq!(empty, json!({"items":[],"next_cursor":null}));
}

#[test]
fn summary_and_export_lists_hide_missing_and_hidden_projects_identically() {
    let (_directory, storage) = metadata_fixture();
    let scoped = grant("g", &["project-a"]);
    for tool in [list_summaries, list_exports] {
        let hidden = tool(&storage, &scoped, &json!({"project_id":"project-hidden"})).unwrap_err();
        let missing =
            tool(&storage, &scoped, &json!({"project_id":"project-nowhere"})).unwrap_err();
        assert_eq!(hidden["code"], "resource.not_found");
        assert_eq!(hidden["code"], missing["code"]);
        assert_eq!(hidden["message"], missing["message"]);
    }
}

#[test]
fn summary_and_export_lists_page_and_bind_cursors_to_their_tool() {
    let (_directory, storage) = metadata_fixture();
    let scoped = grant("g", &["project-a", "project-b"]);
    let (all, pages) = walk(
        |arguments| list_summaries(&storage, &scoped, arguments),
        json!({"page_size":1}),
        "summary_id",
    );
    assert_eq!(all.len(), 4);
    assert!(pages.len() >= 4);

    let first = list_summaries(&storage, &scoped, &json!({"page_size":1})).unwrap();
    let cursor = first["next_cursor"].as_str().unwrap().to_owned();
    let crossed = list_exports(&storage, &scoped, &json!({"cursor":cursor})).unwrap_err();
    assert_eq!(crossed["code"], "validation.failed");

    assert!(validate_arguments(
        "fung.summary.list",
        &json!({"project_id":"p","page_size":2})
    )
    .is_ok());
    assert!(validate_arguments("fung.export.list", &json!({"recording_id":"r"})).is_err());
}

#[test]
fn long_labels_are_cut_so_lists_stay_under_the_reply_cap() {
    let (_directory, storage) = metadata_fixture();
    let long = "n".repeat(20_000);
    commit(
        &storage,
        vec![
            genesis_adapter::upsert(
                "projects",
                json!({
                    "id":"project-long","name":long,"storage_path":SECRET_PATH,
                    "created_at":T,"updated_at":T
                }),
            ),
            speaker_row("spk-long", "project-long", &long),
            recording_row("rec-long", "project-long"),
            segment_row("seg-long", "project-long", "rec-long", Some("spk-long"), 0),
        ],
    );
    let scoped = grant("g", &["project-long"]);

    let projects = list_projects(&storage, &scoped, &json!({})).unwrap();
    let name = projects["items"][0]["name"].as_str().unwrap();
    assert!(name.len() < 1100, "project name was {} bytes", name.len());
    assert!(name.ends_with("[truncated]"));

    let page = get_transcript(&storage, &scoped, &json!({"recording_id":"rec-long"})).unwrap();
    let label = page["items"][0]["speaker_label"].as_str().unwrap();
    assert!(
        label.len() < 1100,
        "speaker label was {} bytes",
        label.len()
    );
    assert_eq!(page["items"][0]["speaker_id"], "spk-long");
}

#[test]
fn summary_and_export_lists_reject_hostile_arguments_and_cursors() {
    let (_directory, storage) = metadata_fixture();
    let scoped = grant("g", &["project-a", "project-b"]);
    let other = grant("other", &["project-a", "project-b"]);

    for page_size in [
        json!(0),
        json!(-1),
        json!(1.5),
        json!("2"),
        json!(null),
        json!(101),
    ] {
        let arguments = json!({ "page_size": page_size });
        for result in [
            list_summaries(&storage, &scoped, &arguments),
            list_exports(&storage, &scoped, &arguments),
        ] {
            assert_eq!(result.unwrap_err()["code"], "validation.failed");
        }
    }
    for tool in ["fung.summary.list", "fung.export.list"] {
        assert!(validate_arguments(tool, &json!({"unknown":1})).is_err());
        assert!(validate_arguments(tool, &json!({"cursor":""})).is_err());
        assert!(validate_arguments(tool, &json!({"cursor":7})).is_err());
    }

    let first = list_summaries(&storage, &scoped, &json!({"page_size":1})).unwrap();
    let cursor = first["next_cursor"].as_str().unwrap().to_owned();
    let mut tampered = cursor.clone();
    let last = tampered.pop().unwrap();
    tampered.push(if last == 'A' { 'B' } else { 'A' });
    for bad in [tampered.as_str(), "not-a-cursor"] {
        let error = list_summaries(&storage, &scoped, &json!({"cursor":bad})).unwrap_err();
        assert_eq!(error["code"], "validation.failed");
    }
    // The same cursor under another grant is refused, and so is a changed filter.
    let foreign = list_summaries(&storage, &other, &json!({"cursor":cursor})).unwrap_err();
    assert_eq!(foreign["code"], "validation.failed");
    let refiltered = list_summaries(
        &storage,
        &scoped,
        &json!({"cursor":cursor,"project_id":"project-b"}),
    )
    .unwrap_err();
    assert_eq!(refiltered["code"], "validation.failed");
}

#[test]
fn summary_and_export_scans_are_bounded_and_count_hidden_rows() {
    let (_directory, storage) = metadata_fixture();
    let mut rows = Vec::new();
    for index in 0..MAX_JOB_SCAN_ROWS_PER_REQUEST + 50 {
        rows.push(summary_row(
            &format!("sum-0-hidden-{index:05}"),
            "project-hidden",
            "whole_story",
        ));
        rows.push(export_row(
            &format!("exp-0-hidden-{index:05}"),
            "project-hidden",
            "srt",
        ));
    }
    commit(&storage, rows);
    let scoped = grant("g", &["project-a"]);

    let (summaries, reads) = walk(
        |arguments| list_summaries(&storage, &scoped, arguments),
        json!({"page_size":10}),
        "summary_id",
    );
    assert_eq!(summaries, ["sum-project-a-1", "sum-project-a-2"]);
    assert!(
        reads
            .iter()
            .all(|&rows| rows <= MAX_JOB_SCAN_ROWS_PER_REQUEST as usize + 1),
        "{reads:?}"
    );
    assert!(reads.len() >= 2, "{reads:?}");

    let (exports, reads) = walk(
        |arguments| list_exports(&storage, &scoped, arguments),
        json!({"page_size":10}),
        "artifact_id",
    );
    assert_eq!(exports, ["exp-project-a-1"]);
    assert!(
        reads
            .iter()
            .all(|&rows| rows <= MAX_JOB_SCAN_ROWS_PER_REQUEST as usize + 1),
        "{reads:?}"
    );
}
