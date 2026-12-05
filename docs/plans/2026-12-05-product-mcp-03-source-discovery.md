---
title: "Product MCP MCP-03: capture source discovery (plan)"
status: implemented-candidate
date: 2026-12-05
owner: Lead (agent-authored; not owner-accepted)
---

# Product MCP MCP-03: capture source discovery

Plan and implementation record for DAG node MCP-03 in the [execution DAG](2026-10-20-product-mcp-execution-dag.json). It depends on MCP-01 and MCP-02, both ACCEPTED in the ledger. The three owner decisions were taken as recommended (owner: "เอาตามที่แนะนำ", 2026-12-05). The code exists but nothing here is acceptance evidence: no agent review, no human review, no real-device run.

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

## Implementation (2026-12-05)

- `src-tauri/src/product_mcp/capture.rs`: `CaptureProbe` trait, `SystemCaptureProbe`, schema and `list_sources`. Tests in `capture_tests.rs` use fake probes (9 tests; 57 `product_mcp` tests pass, clippy `-D warnings` and fmt clean, `tsc` clean).
- `live_meeting.rs`: new `probe_capture_sources(data_root)` returns typed results (a failed probe is `None`/`Failed`, not an error string). `live_capture_devices` is unchanged.
- `live_application_audio.rs`: new `application_executable_name(pid)`. The existing app list uses the audio-session display name, which an app controls and may be a title, and falls back to a string with the PID. Neither is exposed; the MCP list shows only the executable file name, or `Unknown application`.
- `product_mcp.rs`: scope `capture.control` is now grantable; tool visible and callable only with it; `dispatch_with_probe` takes the probe, `start` takes `data_root`. The grant dialog in `ProductMcpSettings.tsx` lists the scope and says it will also cover starting capture later.
- Contract: MCP-03 entry in `contracts/product-mcp-v2.yaml`, compared with `tools/list` by a test.

Differences from the candidate above:

- `unsupported_reason` allows only `device_missing` (or null). A source the probe did not see is absent, so no other reason can attach to a listed source. OS and probe problems are `probe.issues` codes: `microphone_probe_failed`, `loopback_probe_failed`, `application_probe_failed`, `application_capture_os_too_old`, `preferences_unreadable`, `list_truncated`.
- Added `experimental` (true for applications).
- At most 64 sources per kind; device names are cut at 1 KiB.
- A saved selection id is echoed only if it has the shape the app issues (`mic-`/`system-` plus hex, at most 80 bytes), because the preferences file is user-writable.
- A failed probe never marks the saved selection as missing.
- Audit rows hold the tool name and outcome only; no device or application name reaches them (tested).

## Agent review (2026-12-05, not human review)

A read-only agent review (static, nothing run) found no path for a `capture.control`-only grant to see PIDs, titles, paths, raw device ids or project data, or to call other tools or change capture. Fixed afterwards: the tool text said application handles "change between calls" but they are stable while the app runs (text corrected); control characters in OS names are now replaced; two vacuous test assertions were removed and a test now checks that a capture-only grant gets `permission.denied` on job and library tools (58 `product_mcp` tests pass). Not verified by the review: real WASAPI/cpal behaviour, whether each call re-enumerates devices without a cache or rate limit, a probe that hangs, and the UI project binding for a capture grant. Names such as "John's AirPods" go to any `capture.control` client (accepted in decision 1).

## Open points

- **Scope drift:** `capture.control` covers both this list and the MCP-04 start and control tools (as the contract already says). A grant created now for listing will gain start power when MCP-04 ships. The dialog warns about it; an owner may prefer a separate read-only scope such as `capture.read`.
- Application handles are salted per app run; MCP-04 must re-probe and match, not store them.
- Routed (dedicated endpoint) sources are not listed (B-30).

## Not verified

Not run: the real probes on a machine with audio devices, the installed app, a real MCP client, and the non-Windows build. Tests use fake probes only. No review yet. MCP-04 (start, status, control) stays blocked on this node being accepted and on its own contract schemas.
