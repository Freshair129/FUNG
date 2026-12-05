---
title: "Product MCP MCP-03: capture source discovery (plan)"
status: candidate
date: 2026-12-05
owner: Lead (agent-authored; not owner-accepted)
---

# Product MCP MCP-03: capture source discovery

Plan for DAG node MCP-03 in the [execution DAG](2026-10-20-product-mcp-execution-dag.json). It depends on MCP-01 and MCP-02, both ACCEPTED in the ledger. This is a plan with open owner decisions, not an implementation and not acceptance evidence.

## Scope

One tool, `fung.recording.sources.list`, scope `capture.control` (already named in [product-mcp-v2.yaml](../../contracts/product-mcp-v2.yaml) under MCP-03). Read-only. It starts nothing and changes no preference.

DAG exit criteria:

- Return microphone, system-loopback, import and per-app sources only when runtime-probed as available.
- Report permission, device health and unsupported reasons without silently widening capture scope.

## What exists today

The desktop command `live_capture_devices` in `src-tauri/src/live_meeting.rs` already probes:

- microphones through `enumerate_capture_devices(Mic)` (cpal input devices);
- system loopback through `enumerate_capture_devices(SystemLoopback)` (cpal output devices);
- per-application capture through `live_application_audio::capture_supported()` (Windows build 20348 or later) and `active_audio_applications()` (process id and name);
- the selected mic and system device ids from the capture preferences file.

`enumerate_capture_devices` needs no Tauri state. Only the preferences read needs `data_root`, so the MCP handler can call the probes without an `AppHandle`. Routed (dedicated endpoint) sources are a separate mechanism and are not covered by `live_capture_devices`.

## Proposed output (candidate)

```text
sources: [
  { source_id, kind: microphone | system_loopback | application | import,
    display_name, is_default, available, unsupported_reason | null,
    selected_for_capture }
]
probe: { probed_at, application_capture_available, issues: [safe codes] }
```

Rules:

- `source_id` is the existing opaque device id (hash of kind, name and ordinal), never a raw OS device path. For an application it is an opaque per-probe handle, not the process id.
- `available` is true only for a source the probe just saw. Anything not seen is absent, not listed as unavailable, except a selected device that has disappeared, which is listed with `available:false` and a safe `unsupported_reason` code.
- `unsupported_reason` is a closed code set (for example `os_too_old`, `device_missing`, `probe_failed`), not free text and not an OS error string.
- `import` appears as one static entry (file import needs no device).
- Nothing here widens scope: listing a source does not grant the right to capture it. Start (MCP-04) must take a `source_id` from a fresh list and re-check availability.

## Tasks

- [ ] Owner decisions below.
- [ ] Complete the schema for `fung.recording.sources.list` in the contract (single-line JSON schemas, as for MCP-05).
- [ ] `product_mcp/capture.rs`: probe functions behind a small trait so tests inject fake probes (no real audio device in CI).
- [ ] Register the tool (visibility `capture.control`, read-only annotations, audit row with counts only).
- [ ] Tests: fake probes for each source kind, `available:false` for a vanished selected device, closed reason codes, no process id and no raw device name leaks beyond the decided fields, grant without `capture.control` cannot list or see the tool, conformance with the contract.
- [ ] Record results in the implementation report. Real-device and installed-app checks stay NOT_RUN until an owner session.

## Owner decisions needed

1. **Device and application names.** Names such as a headset model or a meeting app are visible to any client holding `capture.control`. Recommendation: include `display_name` for microphones and loopback devices (the agent needs it to explain the choice to the user) and the executable name for applications, but never window titles, process ids or paths. Alternative: opaque ids only, with the user picking in the app.
2. **Per-app sources in the first slice.** Recommendation: include them, because they are already probed and marked experimental in the app; label `kind: application` and carry the experimental flag from the PID-recording work (see the [source marker spec](../specs/2026-12-05-pid-recording-source-marker-spec.md)).
3. **Routed endpoints.** Recommendation: leave them out of MCP-03 and cover them in the E3b adapters (B-30), so this tool does not promise a source the start tool cannot take.

## Not verified

Nothing in this plan has been run. The existing probes were read, not executed. MCP-04 (start, status, control) stays blocked on this node and on its own contract schemas.
