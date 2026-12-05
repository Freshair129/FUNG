//! Tests for MCP-03 capture source discovery. Probes are fakes: no audio
//! device is touched.

use super::super::{
    dispatch_with_probe, required_scopes, sha256, tool_definition, tools_list, validate_arguments,
    Grant, JobEngine,
};
use super::*;
use crate::live_meeting::{ApplicationProbe, CaptureSourceProbe, ProbedDevice};
use crate::product_mcp_transport::{GrantIdentity, ParsedRequest};
use genesis_block_native::{OpenOptions, Storage};
use std::sync::{Arc, Mutex};

const CONTRACT: &str = include_str!("../../../contracts/product-mcp-v2.yaml");

/// Probe with no devices and no application capture, for tests elsewhere.
pub(crate) struct EmptyProbe;

impl CaptureProbe for EmptyProbe {
    fn probe(&self) -> CaptureSourceProbe {
        CaptureSourceProbe {
            microphones: Some(Vec::new()),
            loopbacks: Some(Vec::new()),
            applications: ApplicationProbe::Unsupported,
            selected_mic_id: None,
            selected_system_id: None,
            preferences_unreadable: false,
        }
    }
}

struct FakeProbe(Mutex<Option<CaptureSourceProbe>>);

impl FakeProbe {
    fn once(probe: CaptureSourceProbe) -> Self {
        Self(Mutex::new(Some(probe)))
    }
}

impl CaptureProbe for FakeProbe {
    fn probe(&self) -> CaptureSourceProbe {
        self.0.lock().unwrap().take().expect("probe used once")
    }
}

fn device(id: &str, name: &str, is_default: bool) -> ProbedDevice {
    ProbedDevice {
        id: id.to_owned(),
        name: name.to_owned(),
        is_default,
    }
}

fn full_probe() -> CaptureSourceProbe {
    CaptureSourceProbe {
        microphones: Some(vec![
            device("mic-aa01", "Headset Mic", true),
            device("mic-aa02", "Room Mic", false),
        ]),
        loopbacks: Some(vec![device("system-bb01", "Speakers", true)]),
        applications: ApplicationProbe::Available(vec![
            (987654321, Some("meeting.exe".to_owned())),
            (123456789, None),
        ]),
        selected_mic_id: Some("mic-aa02".to_owned()),
        selected_system_id: Some("system-bb01".to_owned()),
        preferences_unreadable: false,
    }
}

fn run(probe: CaptureSourceProbe) -> Value {
    list_sources(&FakeProbe::once(probe))
}

fn of_kind<'a>(reply: &'a Value, kind: &str) -> Vec<&'a Value> {
    reply["sources"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|source| source["kind"] == kind)
        .collect()
}

#[test]
fn every_probed_kind_is_listed_and_import_is_always_present() {
    let reply = run(full_probe());
    assert_eq!(of_kind(&reply, "microphone").len(), 2);
    assert_eq!(of_kind(&reply, "system_loopback").len(), 1);
    assert_eq!(of_kind(&reply, "application").len(), 2);
    let import = of_kind(&reply, "import");
    assert_eq!(import.len(), 1);
    assert_eq!(import[0]["source_id"], "import");
    assert_eq!(import[0]["available"], true);
    assert_eq!(reply["probe"]["application_capture_available"], true);
    assert_eq!(reply["probe"]["issues"], json!([]));

    let selected = of_kind(&reply, "microphone")
        .into_iter()
        .filter(|source| source["selected_for_capture"] == true)
        .map(|source| source["source_id"].clone())
        .collect::<Vec<_>>();
    assert_eq!(selected, vec![json!("mic-aa02")]);
    assert_eq!(of_kind(&reply, "microphone")[0]["is_default"], true);
    for source in of_kind(&reply, "application") {
        assert_eq!(source["experimental"], true);
        assert_eq!(source["selected_for_capture"], false);
    }
}

#[test]
fn applications_expose_neither_process_ids_nor_titles_and_handles_are_opaque() {
    let mut probe = full_probe();
    probe.applications =
        ApplicationProbe::Available(vec![(987654321, Some("meeting.exe".to_owned()))]);
    let text = run(probe).to_string();
    assert!(!text.contains("987654321"), "process id leaked: {text}");

    let reply = run(CaptureSourceProbe {
        applications: ApplicationProbe::Available(vec![
            (987654321, Some("meeting.exe".to_owned())),
            (123456789, None),
        ]),
        ..full_probe()
    });
    let apps = of_kind(&reply, "application");
    assert_eq!(apps[0]["display_name"], "meeting.exe");
    assert_eq!(apps[1]["display_name"], "Unknown application");
    let first = apps[0]["source_id"].as_str().unwrap();
    assert!(first.starts_with("app-"));
    assert_ne!(first, apps[1]["source_id"].as_str().unwrap());
    assert!(!first.contains("987654321"));
}

#[test]
fn a_vanished_saved_selection_is_listed_unavailable_with_a_closed_reason() {
    let reply = run(CaptureSourceProbe {
        selected_mic_id: Some("mic-dead01".to_owned()),
        selected_system_id: Some("system-dead02".to_owned()),
        ..full_probe()
    });
    let gone = reply["sources"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|source| source["available"] == false)
        .collect::<Vec<_>>();
    assert_eq!(gone.len(), 2);
    for source in gone {
        assert_eq!(source["unsupported_reason"], "device_missing");
        assert_eq!(source["selected_for_capture"], true);
        assert_eq!(source["display_name"], Value::Null);
    }
    // Available sources never carry a reason.
    for source in reply["sources"].as_array().unwrap() {
        if source["available"] == true {
            assert_eq!(source["unsupported_reason"], Value::Null);
        }
    }
}

#[test]
fn hostile_saved_selection_ids_are_not_echoed() {
    for bad in [
        "C:\\Users\\owner\\secret.wav",
        "mic-not hex",
        "mic-",
        "system-aa01",
        &format!("mic-{}", "a".repeat(200)),
    ] {
        let reply = run(CaptureSourceProbe {
            selected_mic_id: Some(bad.to_owned()),
            ..full_probe()
        });
        assert!(
            reply["sources"]
                .as_array()
                .unwrap()
                .iter()
                .all(|source| source["source_id"] != bad),
            "echoed {bad}"
        );
        assert!(reply["sources"]
            .as_array()
            .unwrap()
            .iter()
            .all(|source| source["available"] == true));
    }
}

#[test]
fn failed_probes_become_safe_codes_not_error_text_and_missing_devices_are_not_invented() {
    let reply = run(CaptureSourceProbe {
        microphones: None,
        loopbacks: None,
        applications: ApplicationProbe::Failed,
        selected_mic_id: Some("mic-aa02".to_owned()),
        selected_system_id: None,
        preferences_unreadable: true,
    });
    assert_eq!(
        reply["probe"]["issues"],
        json!([
            "preferences_unreadable",
            "microphone_probe_failed",
            "loopback_probe_failed",
            "application_probe_failed"
        ])
    );
    assert_eq!(reply["probe"]["application_capture_available"], false);
    // A failed probe proves nothing, so the saved selection is not reported gone.
    assert_eq!(reply["sources"].as_array().unwrap().len(), 1);
    assert_eq!(reply["sources"][0]["kind"], "import");

    let old_os = run(CaptureSourceProbe {
        applications: ApplicationProbe::Unsupported,
        ..full_probe()
    });
    assert_eq!(
        old_os["probe"]["issues"],
        json!(["application_capture_os_too_old"])
    );
    assert!(of_kind(&old_os, "application").is_empty());
}

#[test]
fn long_names_and_long_lists_are_bounded() {
    let many = (0..MAX_SOURCES_PER_KIND + 10)
        .map(|index| device(&format!("mic-{index:02x}"), &"n".repeat(5000), false))
        .collect::<Vec<_>>();
    let reply = run(CaptureSourceProbe {
        microphones: Some(many),
        selected_mic_id: None,
        ..full_probe()
    });
    assert_eq!(of_kind(&reply, "microphone").len(), MAX_SOURCES_PER_KIND);
    assert_eq!(reply["probe"]["issues"], json!(["list_truncated"]));
    for source in of_kind(&reply, "microphone") {
        assert!(source["display_name"].as_str().unwrap().len() < 1100);
    }
    assert!(reply.to_string().len() < 256 * 1024);
}

#[test]
fn reply_matches_its_own_output_schema_shape() {
    let reply = run(full_probe());
    let schema = output_schema();
    let allowed_source = schema["properties"]["sources"]["items"]["properties"]
        .as_object()
        .unwrap();
    for source in reply["sources"].as_array().unwrap() {
        let keys = source.as_object().unwrap();
        assert_eq!(keys.len(), allowed_source.len());
        assert!(keys.keys().all(|key| allowed_source.contains_key(key)));
    }
    let issue_codes = schema["properties"]["probe"]["properties"]["issues"]["items"]["enum"]
        .as_array()
        .unwrap();
    for issue in reply["probe"]["issues"].as_array().unwrap() {
        assert!(issue_codes.contains(issue));
    }
}

fn contract_tool() -> std::collections::BTreeMap<String, Value> {
    let start = CONTRACT.find("\n  MCP-03:\n").expect("MCP-03 family");
    let end = CONTRACT[start..]
        .find("\n  MCP-04:\n")
        .expect("MCP-04 family")
        + start;
    let family = &CONTRACT[start..end];
    let marker = format!("- name: \"{SOURCES_TOOL}\"\n");
    let tool_start = family.find(&marker).expect("tool entry") + marker.len();
    let mut fields = std::collections::BTreeMap::new();
    for line in family[tool_start..].lines() {
        let line = line.trim_start();
        let (key, raw) = line.split_once(": ").expect("key: value");
        fields.insert(
            key.to_owned(),
            serde_json::from_str(raw).unwrap_or_else(|_| json!(raw)),
        );
    }
    fields
}

#[test]
fn source_tool_schema_matches_the_contract() {
    let contract = contract_tool();
    let runtime = tool_definition(SOURCES_TOOL);
    for key in ["description", "inputSchema", "outputSchema", "annotations"] {
        assert_eq!(contract[key], runtime[key], "{key}");
    }
    assert_eq!(contract["required_scopes"], json!(["capture.control"]));
    assert_eq!(
        contract["required_scopes"],
        json!(required_scopes(SOURCES_TOOL))
    );
    assert_eq!(runtime["annotations"]["readOnlyHint"], true);
}

#[test]
fn only_a_capture_control_grant_sees_and_can_call_the_tool() {
    let directory = tempfile::tempdir().unwrap();
    let storage = Storage::open(OpenOptions {
        path: directory.path().display().to_string(),
        page_cache_mb: Some(16),
        read_only: Some(false),
        vector_dim: Some(4),
        retention: None,
    })
    .unwrap();
    crate::genesis_adapter::install(&storage).unwrap();
    let storage = Arc::new(storage);
    for (id, scopes) in [
        ("g-capture", vec!["capture.control"]),
        ("g-read", vec!["workspace.read", "job.control"]),
    ] {
        crate::genesis_adapter::commit_rows(
            &storage,
            vec![crate::genesis_adapter::upsert(
                "product_mcp_grants",
                json!({
                    "id": id, "workspace_id": "workspace-test", "client_name": "test-client",
                    "client_version": null, "scopes_json": scopes, "project_scope_json": [],
                    "all_projects": false, "token_sha256": sha256(id.as_bytes()),
                    "credential_account": format!("product-mcp/{id}"), "active": true,
                    "expires_at": null, "created_at": "2026-12-05T00:00:00Z", "revoked_at": null
                }),
            )],
        )
        .unwrap();
    }
    let jobs = JobEngine::new(Arc::clone(&storage));
    let operations = Mutex::new(());
    let call = |grant_id: &str, arguments: Value| {
        let request = ParsedRequest {
            request_id: Some(json!(1)),
            notification: false,
            method: "tools/call".to_owned(),
            params: json!({"name":SOURCES_TOOL,"arguments":arguments}),
            tool_name: Some(SOURCES_TOOL.to_owned()),
            authorization: None,
        };
        let reply = dispatch_with_probe(
            &storage,
            &jobs,
            "workspace-test",
            &operations,
            &FakeProbe::once(full_probe()),
            &request,
            &GrantIdentity::new(grant_id).unwrap(),
        );
        reply.body.unwrap()["result"].clone()
    };
    let error_code = |result: &Value| {
        serde_json::from_str::<Value>(result["content"][0]["text"].as_str().unwrap()).unwrap()
            ["code"]
            .clone()
    };

    let capture = crate::product_mcp::grant_by_id(&storage, "g-capture").unwrap();
    let other = crate::product_mcp::grant_by_id(&storage, "g-read").unwrap();
    let names = |grant: &Grant| {
        tools_list(grant)["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["name"].as_str().map(str::to_owned))
            .collect::<Vec<_>>()
    };
    assert!(names(&capture).contains(&SOURCES_TOOL.to_owned()));
    assert!(!names(&other).contains(&SOURCES_TOOL.to_owned()));
    // The scope grants only discovery: no job or library tool comes with it.
    assert!(!names(&capture).contains(&"fung.job.list".to_owned()));
    assert!(!names(&capture).contains(&"fung.job.control".to_owned()));

    let ok = call("g-capture", json!({}));
    assert!(ok.get("isError").is_none(), "{ok}");
    assert_eq!(
        ok["structuredContent"]["sources"].as_array().unwrap().len(),
        6
    );

    for other_tool in ["fung.job.list", "fung.job.control", "fung.project.list"] {
        let request = ParsedRequest {
            request_id: Some(json!(2)),
            notification: false,
            method: "tools/call".to_owned(),
            params: json!({"name":other_tool,"arguments":{}}),
            tool_name: Some(other_tool.to_owned()),
            authorization: None,
        };
        let reply = dispatch_with_probe(
            &storage,
            &jobs,
            "workspace-test",
            &operations,
            &EmptyProbe,
            &request,
            &GrantIdentity::new("g-capture").unwrap(),
        );
        let result = reply.body.unwrap()["result"].clone();
        assert_eq!(result["isError"], true, "{other_tool}");
        assert_eq!(error_code(&result), "permission.denied", "{other_tool}");
    }

    let denied = call("g-read", json!({}));
    assert_eq!(denied["isError"], true);
    assert_eq!(error_code(&denied), "permission.denied");

    let rejected = call("g-capture", json!({"device":"x"}));
    assert_eq!(rejected["isError"], true);
    assert_eq!(error_code(&rejected), "validation.failed");
    assert!(validate_arguments(SOURCES_TOOL, &json!({})).is_ok());
    assert!(validate_arguments(SOURCES_TOOL, &json!({"project_id":"p"})).is_err());

    // The audit row records the tool and outcome and nothing from the probe.
    let audit = crate::genesis_adapter::query(
        &storage,
        "product_mcp_audit",
        &["tool_name", "outcome", "object_ids_json"],
        vec![],
        50,
    )
    .unwrap();
    let text = serde_json::to_string(&audit).unwrap();
    assert!(text.contains(SOURCES_TOOL));
    assert!(!text.contains("Headset Mic"));
    assert!(!text.contains("mic-aa01"));
    assert!(!text.contains("meeting.exe"));
}

#[test]
fn control_characters_in_os_names_are_replaced_before_the_reply() {
    let reply = run(CaptureSourceProbe {
        microphones: Some(vec![device(
            "mic-aa01",
            "Evil\u{0}\n\u{1b}[31mMic\u{7}",
            false,
        )]),
        selected_mic_id: None,
        ..full_probe()
    });
    let name = of_kind(&reply, "microphone")[0]["display_name"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!name.chars().any(char::is_control), "{name:?}");
    assert!(name.starts_with("Evil"));
}
