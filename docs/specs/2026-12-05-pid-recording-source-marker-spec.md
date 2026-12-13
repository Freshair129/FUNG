---
version: "0.2.0b"
created_at: "2026-12-05T00:00:00+07:00,Claude,base-main"
last_update: "2026-12-13T00:00:00+07:00,Claude"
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

## 5. Owner decisions (2026-12-13, in chat)

1. **Option B decided.** New nullable `recordings.capture_scope` column; `source` is unchanged. Implemented as GenesisBlockDB schema v21 (additive, one nullable text column).
2. **Badge wording decided: "Application".** Placement (agent choice, not an owner decision, noted in the PR): next to the existing source label in each Archive list row (`RecordingReview.tsx`, `recordingCaptureScopeBadge`). It is not added to the detail header.
3. **Routed recordings: out of scope.** They get no explicit scope value and no badge in this change; they keep `source = "routed_endpoint"`.

Implementation notes: `capture_scope` is written only by `live_meeting::start_desktop_capture` (`"application_process"` when a selected application started the capture, otherwise `"microphone"`); `genesis_adapter::CaptureRecord` carries it through chunk and finish rewrites; every reader maps NULL and unknown values to `"microphone"`. The recording list exposes it as `captureScope`. Whole-row rewrites of `recordings` that rebuild the row from a query must carry the column (a column the upsert omits is cleared): `genesis_adapter` chunk/finish, `speaker_merge::persist_attribution` and `routed_capture::recording_terminal` do; `capture_source_custody` mutates the fetched row and keeps it; import and Zoom paths only create new rows.

## 6. Verification status

Implemented on branch `feat/b15-capture-scope`. RUN: Rust unit tests for scope write with and without a selected application, chunk and finish rewrite preservation, legacy and unknown values, the schema v21 migration, and preservation across the speaker-merge rewrite and the routed terminal rewrite; frontend tests for badge present, absent and legacy; `tsc --noEmit`. NOT_RUN: a real application capture (still under the PID experimental warning and issue #96), the installed app, a visual check of the badge, and export/MCP/backup behavior beyond leaving `source` unchanged and not adding the column to those paths.

## Version Diff

| Version | Change |
| --- | --- |
| 0.0.0 → 0.1.0b | Initial draft for backlog B-15. |
| 0.1.0b → 0.2.0b | Record owner decisions (option B, "Application", routed out of scope) and implementation/verification status. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0b | 2026-12-05 | candidate | Draft marker spec for PID recordings; not reviewed or approved. | working-tree; base main | Claude |
| 0.2.0b | 2026-12-13 | candidate | Owner decisions recorded; capture_scope implemented (schema v21, badge in Archive list). Not run: real application capture, installed app. | pending; base main 12d1a2b | Claude |
