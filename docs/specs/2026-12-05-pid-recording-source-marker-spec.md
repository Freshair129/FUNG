---
version: "0.1.0b"
created_at: "2026-12-05T00:00:00+07:00,Claude,base-main"
last_update: "2026-12-05T00:00:00+07:00,Claude"
status: "candidate"
superseded_by: null
attributes:
  domain: "capture"
  doc_type: "feature-spec"
  scope: "Recording-level marker for selected-application (PID) recordings and the Archive badge (backlog B-15)"
  language: "English"
---

# FUNG — Selected-Application Recording Source Marker

## 1. Problem

The endpoint-first plan stopped task E2.3 (the Archive badge for selected-application recordings) because the app cannot tell such a recording from a plain microphone one. Facts checked in source on 2026-12-05:

- `live_meeting::start_desktop_capture` always writes `recordings.source = "microphone"` (`src-tauri/src/live_meeting.rs`, row upsert near line 2664). The selected process id is validated (`validate_active_audio_application`) and used to start capture, but it is not stored on the recording row. The plan says the PID appears only in an audit event.
- Routed recordings already use a distinct value, `"routed_endpoint"`, and code branches on it (`job_engine.rs`, `RecordingReview.tsx`). Imports use their own values.
- `genesis_adapter::capture` rewrites the whole `recordings` row on every chunk and defaults a missing `source` to `"microphone"`. Any new marker must be carried through that rewrite or it is silently erased (the same class of bug that once relabelled imports).
- `audio_export.rs` treats only `"desktop"` and `"microphone"` as live captures with no single source file; any other value is assumed to have an import path and goes to a transcode branch. A new `source` value therefore breaks export unless that check is updated.

## 2. Options

| Option | Change | Risk |
| --- | --- | --- |
| A. New `source` value, for example `"application_process"` | One string; follows the `"routed_endpoint"` precedent | Every `source` consumer must be audited (export, retry routing, MCP, mobile sync, backup). A missed branch treats the recording as an import. |
| B. New nullable column, for example `capture_scope` (`"microphone"`, `"application_process"`), `source` unchanged | Existing `source` consumers keep working | Needs a schema/migration change through the GenesisBlockDB adapter, and the chunk rewrite must carry the column. |

Recommendation (proposal, not approval): **B**. It keeps `source` meaning "how it entered FUNG" and adds one orthogonal fact, so no existing branch changes behaviour. Store only the scope label, never the PID or the process name, because a PID is meaningless after the session and a process name can reveal what the user ran.

## 3. Requirements

| ID | Requirement |
| --- | --- |
| SM-01 | A recording started with a selected application stores `capture_scope = "application_process"`; all other desktop starts store `"microphone"`; rows without the column read as `"microphone"` (legacy). |
| SM-02 | `append_capture_chunk` and `finish_capture` rewrites carry `capture_scope` unchanged (test: write, append, finish, read back). |
| SM-03 | The PID and process name are not written to the recording row, the manifest, MCP output or backups. |
| SM-04 | The Archive badge shows only when `capture_scope = "application_process"`; legacy rows show nothing. It is a label, not a quality or safety claim. |
| SM-05 | Export, retry routing, MCP read tools and backup/restore treat the new column as optional and ignore unknown values. |
| SM-06 | Migration is additive; older builds reading a newer database ignore the column. Rollback needs no data change. |

## 4. Tests required

- Rust: start with and without a selected application and read back the scope; chunk rewrite preserves it; legacy row reads `"microphone"`; export of an application recording unchanged from microphone behaviour.
- Frontend: badge present for application scope, absent otherwise and for legacy rows.
- Not required here: a real application capture (still under the PID experimental warning and issue #96).

## 5. Open decisions for the owner

1. Option A or B (recommendation B).
2. Badge wording and placement; the plan only says "Archive badge".
3. Whether routed recordings should also get an explicit scope value for symmetry (recommendation: not in this change).

## 6. Verification status

Documentation only. NOT_RUN: schema change, Rust and frontend tests, installed app. The source facts in section 1 were read from the repository at the commit current on 2026-12-05; line numbers may drift.

## Version Diff

| Version | Change |
| --- | --- |
| 0.0.0 → 0.1.0b | Initial draft for backlog B-15. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0b | 2026-12-05 | candidate | Draft marker spec for PID recordings; not reviewed or approved. | working-tree; base main | Claude |
