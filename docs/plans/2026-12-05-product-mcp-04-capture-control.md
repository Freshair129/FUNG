---
title: "Product MCP MCP-04: capture start, status and control (plan)"
status: candidate
date: 2026-12-05
owner: Lead (agent-authored; not owner-accepted)
---

# Product MCP MCP-04: capture start, status and control

Plan for DAG node MCP-04. Not started in code. It depends on MCP-03, which is merged (PRs #177, #178) but still IN_PROGRESS in the ledger: not human-accepted, no real-device run. Per the DAG, MCP-04 should not start until MCP-03 is accepted, so this is analysis only.

## What the code does today (read, not run)

- `live_meeting_start` (`src-tauri/src/live_meeting.rs`) needs a Tauri `AppHandle` and `AppState`. The Product MCP server has neither (`product_mcp::start` gets storage, jobs, workspace id, an operations lock and `data_root`). Starting capture from MCP needs a handle passed in, or a command channel to the app.
- Start **overwrites the saved capture preferences** (mic and system device ids). An MCP start would silently change what the user selected in the app, unless that write is skipped for MCP.
- Start refuses when a session is active or playback is busy (`NativeCaptureGuard`), so one capture at a time already holds.
- `live_meeting_stop` only sets a stop flag and returns the recording id; the saved recording and processing job ids arrive later. The DAG says stop must return both, so it needs a wait or a poll tool.
- `live_meeting_status` returns active, stopping, project id, recording id, elapsed ms. No state for paused.
- **No pause or resume exists** in `live_meeting.rs`. The DAG title lists them; backlog #134 (auto pause/resume) is an open owner decision.
- `fung.project.create` (scope `workspace.write`) is in the same node and has no implementation either.

## Proposed slices

1. **Status only** (`fung.recording.status`, `workspace.read`): active, stopping, recording id, project id (grant-checked), elapsed. Read-only, needs only a shared view of the live session. Safe first slice.
2. **Start/stop** (`fung.recording.start`, `fung.recording.control` with stop), `capture.control`, idempotency key, takes a `source_id` from a fresh `fung.recording.sources.list` and re-checks availability; does not write preferences; project must be in the grant.
3. **Pause/resume** only after the owner decides #134 and the capture engine supports it.
4. **`fung.project.create`** with `workspace.write` and its own scope design.

## Owner decisions needed

1. **Remote start and consent.** An MCP client starting a microphone or system-audio recording is a privacy-critical action. Options: (a) every MCP start needs a visible in-app confirmation click; (b) a per-grant "may start without asking" switch, off by default; (c) status and stop only for MCP, start stays in the app. Recommendation: (a) at first, with the recording indicator always on and a stop button that a client cannot disable.
2. **Scope split.** `capture.control` covers listing (live now) and start/stop. A grant made for listing gains start power with slice 2. Recommendation: add a read-only `capture.read` for listing and keep `capture.control` for start/stop before slice 2 ships.
3. **Preferences.** Recommendation: MCP start never writes the saved device selection.
4. **Recording a third party.** Meetings include other people. Whether a client may start without a person present (scheduled capture is MCP-16) needs the same consent rule as the app's in-app voice consent wording, which is still an owner decision.

## Not verified

Nothing here was run. The command signatures were read only. No tests, no installed app, no real device.
