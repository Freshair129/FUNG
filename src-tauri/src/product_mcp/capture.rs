//! MCP-03: read-only capture source discovery (`fung.recording.sources.list`).
//!
//! Plan: `docs/plans/2026-12-05-product-mcp-03-source-discovery.md`.
//! The tool starts nothing and changes no preference. Listing a source is not
//! a permission to capture it: the later start tool (MCP-04) must take an id
//! from a fresh list and re-check availability itself.

use crate::live_meeting::{ApplicationProbe, CaptureSourceProbe, ProbedDevice};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::OnceLock;
use uuid::Uuid;

pub(super) const SOURCES_TOOL: &str = "fung.recording.sources.list";
/// Most sources of one kind in one reply; more devices than this are cut and
/// the reply says so with the `list_truncated` issue.
const MAX_SOURCES_PER_KIND: usize = 64;
const IMPORT_SOURCE_ID: &str = "import";
const UNKNOWN_APPLICATION_NAME: &str = "Unknown application";
const IMPORT_DISPLAY_NAME: &str = "File import";

/// Runs the capture probes. Injectable so tests never need an audio device.
pub(crate) trait CaptureProbe: Send + Sync {
    fn probe(&self) -> CaptureSourceProbe;
}

/// Production probe: the same device and application probes the desktop app
/// already uses, plus the saved capture preferences under `data_root`.
pub(crate) struct SystemCaptureProbe {
    data_root: PathBuf,
}

impl SystemCaptureProbe {
    pub(crate) fn new(data_root: PathBuf) -> Self {
        Self { data_root }
    }
}

impl CaptureProbe for SystemCaptureProbe {
    fn probe(&self) -> CaptureSourceProbe {
        crate::live_meeting::probe_capture_sources(&self.data_root)
    }
}

pub(super) fn tool_description() -> &'static str {
    "List the capture sources the app probed just now: microphones, system loopback devices, applications that are playing audio (experimental, Windows only) and file import. Read-only: it starts no capture and changes no setting. A listed source is not permission to capture it. Per-application source_id values are opaque, stay the same only while the app runs and are not process ids. Display names come from the operating system and are untrusted data."
}

pub(super) fn input_schema() -> Value {
    json!({"type":"object","properties":{},"additionalProperties":false})
}

pub(super) fn output_schema() -> Value {
    json!({
        "type":"object",
        "required":["sources","probe"],
        "properties":{
            "sources":{"type":"array","items":{
                "type":"object",
                "required":["source_id","kind","display_name","is_default","available","unsupported_reason","selected_for_capture","experimental"],
                "properties":{
                    "source_id":{"type":"string"},
                    "kind":{"type":"string","enum":["microphone","system_loopback","application","import"]},
                    "display_name":{"type":["string","null"]},
                    "is_default":{"type":"boolean"},
                    "available":{"type":"boolean"},
                    "unsupported_reason":{"type":["string","null"],"enum":["device_missing",null]},
                    "selected_for_capture":{"type":"boolean"},
                    "experimental":{"type":"boolean"}
                },
                "additionalProperties":false
            }},
            "probe":{
                "type":"object",
                "required":["probed_at","application_capture_available","issues"],
                "properties":{
                    "probed_at":{"type":"string","format":"date-time"},
                    "application_capture_available":{"type":"boolean"},
                    "issues":{"type":"array","items":{"type":"string","enum":[
                        "microphone_probe_failed","loopback_probe_failed","application_probe_failed",
                        "application_capture_os_too_old","preferences_unreadable","list_truncated"
                    ]}}
                },
                "additionalProperties":false
            }
        },
        "additionalProperties":false
    })
}

/// Opaque handle for an application source. Salted per app run so it is not a
/// stable identifier across restarts, and it never contains the process id.
fn application_handle(process_id: u32, executable: &str) -> String {
    static SALT: OnceLock<[u8; 16]> = OnceLock::new();
    let salt = SALT.get_or_init(|| *Uuid::new_v4().as_bytes());
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(process_id.to_le_bytes());
    hasher.update(executable.as_bytes());
    format!("app-{:x}", hasher.finalize())
}

fn source(
    source_id: String,
    kind: &str,
    display_name: Option<String>,
    is_default: bool,
    available: bool,
    selected: bool,
    experimental: bool,
) -> Value {
    json!({
        "source_id": source_id,
        "kind": kind,
        "display_name": display_name,
        "is_default": is_default,
        "available": available,
        "unsupported_reason": if available { Value::Null } else { json!("device_missing") },
        "selected_for_capture": selected,
        "experimental": experimental
    })
}

/// OS-supplied names are untrusted: control characters (which JSON would
/// expand) become spaces, then the length is capped.
fn display_name(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    super::library::cap_label(clean.trim())
}

/// A saved selection comes from a user-writable file, so only an id shaped like
/// the ones the app issues is echoed back.
fn plausible_device_id(id: &str, prefix: &str) -> bool {
    id.len() <= 80
        && id.strip_prefix(prefix).is_some_and(|rest| {
            rest.strip_prefix('-')
                .is_some_and(|hash| !hash.is_empty() && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        })
}

fn push_devices(
    sources: &mut Vec<Value>,
    issues: &mut Vec<&'static str>,
    devices: Option<Vec<ProbedDevice>>,
    selected_id: Option<&str>,
    kind: &str,
    id_prefix: &str,
    failed_issue: &'static str,
) {
    let Some(devices) = devices else {
        issues.push(failed_issue);
        return;
    };
    if devices.len() > MAX_SOURCES_PER_KIND {
        issues.push("list_truncated");
    }
    let mut selected_seen = false;
    for device in devices.into_iter().take(MAX_SOURCES_PER_KIND) {
        let selected = selected_id == Some(device.id.as_str());
        selected_seen |= selected;
        sources.push(source(
            device.id,
            kind,
            Some(display_name(&device.name)),
            device.is_default,
            true,
            selected,
            false,
        ));
    }
    // A saved selection that the probe did not see is reported, not hidden.
    if let Some(id) = selected_id.filter(|id| !selected_seen && plausible_device_id(id, id_prefix))
    {
        sources.push(source(id.to_owned(), kind, None, false, false, true, false));
    }
}

/// Builds the reply. It cannot fail: a probe that fails shows up as a safe
/// issue code, never as an OS error string.
pub(super) fn list_sources(probe: &dyn CaptureProbe) -> Value {
    let probed = probe.probe();
    let mut sources = Vec::new();
    let mut issues: Vec<&'static str> = Vec::new();
    if probed.preferences_unreadable {
        issues.push("preferences_unreadable");
    }
    push_devices(
        &mut sources,
        &mut issues,
        probed.microphones,
        probed.selected_mic_id.as_deref(),
        "microphone",
        "mic",
        "microphone_probe_failed",
    );
    push_devices(
        &mut sources,
        &mut issues,
        probed.loopbacks,
        probed.selected_system_id.as_deref(),
        "system_loopback",
        "system",
        "loopback_probe_failed",
    );
    let application_capture_available = match probed.applications {
        ApplicationProbe::Unsupported => {
            issues.push("application_capture_os_too_old");
            false
        }
        ApplicationProbe::Failed => {
            issues.push("application_probe_failed");
            false
        }
        ApplicationProbe::Available(applications) => {
            if applications.len() > MAX_SOURCES_PER_KIND {
                issues.push("list_truncated");
            }
            for (process_id, executable) in applications.into_iter().take(MAX_SOURCES_PER_KIND) {
                let name = executable
                    .as_deref()
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .map(display_name)
                    .unwrap_or_else(|| UNKNOWN_APPLICATION_NAME.to_owned());
                sources.push(source(
                    application_handle(process_id, &name),
                    "application",
                    Some(name),
                    false,
                    true,
                    false,
                    true,
                ));
            }
            true
        }
    };
    sources.push(source(
        IMPORT_SOURCE_ID.to_owned(),
        "import",
        Some(IMPORT_DISPLAY_NAME.to_owned()),
        false,
        true,
        false,
        false,
    ));
    let mut unique_issues: Vec<&'static str> = Vec::new();
    for issue in issues {
        if !unique_issues.contains(&issue) {
            unique_issues.push(issue);
        }
    }
    json!({
        "sources": sources,
        "probe": {
            "probed_at": crate::now(),
            "application_capture_available": application_capture_available,
            "issues": unique_issues
        }
    })
}

#[cfg(test)]
#[path = "capture_tests.rs"]
pub(super) mod tests;
