---
version: "0.3.0b"
created_at: "2026-12-03"
last_update: "2026-12-03"
status: "candidate"
superseded_by: null
attributes:
  domain: "local-first-audio-ai"
  doc_type: "specification"
  scope: "FUNG Desktop — rename and delete a recording or a project (meeting), with a delete preview, crash-safe purge, and the retention rules that apply to backups, exports, people data and the local API"
  language: "Thai-first"
---

# FUNG Desktop — เปลี่ยนชื่อและลบบันทึกเสียง/โครงการ

## 1. Classification

| Field | Value |
| --- | --- |
| Complexity | C-3 — Documentation-Driven Implementation, หลาย phase |
| Risk | HIGH — ลบข้อมูลประชุมออกจาก FUNG โดยไม่มีปุ่มย้อนกลับในแอป (ยกเว้นถังขยะตาม OD-1 หรือการกู้คืนข้อมูลสำรองที่ทำไว้ก่อนลบ, §6.4), แตะ encrypted people/voice data, ไฟล์บนดิสก์ และ ledger ที่ใช้ร่วมกันหลาย module |
| Parent architecture | [`../Desktop/ARCHITECTURE.md`](../Desktop/ARCHITECTURE.md), [`../architecture/MEETING_INTELLIGENCE_DOMAINS.md`](../architecture/MEETING_INTELLIGENCE_DOMAINS.md) (D8 Consent & Data Lifecycle: "retention/revoke") |
| Related contracts | [`../../contracts/voice-identity-v1.yaml`](../../contracts/voice-identity-v1.yaml) (open PR #156, rules `lifecycle.delete_recording` and `lifecycle.flag_off`), [`../../contracts/product-mcp-v2.yaml`](../../contracts/product-mcp-v2.yaml) (scope `data.delete` is future-gated), [routed playback quarantine](2026-10-29-routed-playback-quarantine-contract.md) (lease revoke) |
| Requirement IDs | Proposed FR-124 to FR-129 and NFR-111 (§12). They are not registered yet. Add them to [`../Desktop/LIVE_MEETING_EXTERNAL_RETRIEVAL_REQUIREMENTS.md`](../Desktop/LIVE_MEETING_EXTERNAL_RETRIEVAL_REQUIREMENTS.md) only after the owner approves this spec. |
| Approval state | **Not approved.** This is a candidate spec. It does not authorize implementation. The owner must answer §10 first. |

### Changelog

| Version | Date | Change |
| --- | --- | --- |
| 0.1.0b | 2026-12-03 | First candidate draft. |
| 0.2.0b | 2026-12-03 | Revised after an independent review that returned READY-FOR-OWNER: no. Added the storage-path authority check and a handle-relative recursive delete (§5.5). Removed the claim that backups skip tombstoned data, and the compaction overclaim; "delete" now means removed from FUNG, not unrecoverable from disk (§6.4, §6.5, OD-10). Completed the inventory with where each item lives: legacy `fung.db`, `intent_inferences`, diarization leftovers, `imports/`, the Genesis native graph, MCP idempotency JSON, `delegated_jobs.checkpoint_json`, and the four PR #156 voice tables (§5.1, §5.2). Writers must reject tombstoned ids; the backup lock covers `purging` (§5.4, §6.3). Private-asset rows have one behaviour (§5.3). Added the voice `flag_off` rule, owner decisions OD-10 to OD-14, and resolved FK and idempotency facts in §14. |
| 0.3.0b | 2026-12-03 | Revised after a second review. Genesis has no conditional writes, so the "check in the same commit" rule is replaced by an app-level lifecycle fence that covers row writers and file writers (§5.6); step 5 stops non-job writers; step 8 runs again after step 9. A backup after purge has the data logically absent, though old bytes may remain in database free pages (§6.4, §6.5, OD-10). Voice: delete is blocked with `VOICE_DELETE_HOOK_MISSING` when PR #156 voice tables exist without the P4 hook (§6.3, §13). `meeting_private_assets` also has an FK to `identity_vaults`. Reworded "cannot be undone" copy to name backup restore. P2 split into P2a (core) and P2b (reader/writer hardening). PR #156 cited without a hash. |

## 2. ปัญหาและสถานะปัจจุบัน

ผู้ใช้ลบหรือเปลี่ยนชื่อบันทึกเสียง (recording) หรือโครงการ/การประชุม (project) ใน FUNG Desktop ไม่ได้เลย ข้อมูลประชุมจึงค้างอยู่ในเครื่องตลอดไป ซึ่งเป็นปัญหาด้าน privacy และทำให้ผู้ใช้ทำตามคำขอ "ลบข้อมูลของฉัน" ของผู้เข้าร่วมประชุมไม่ได้

**What "delete" means in this spec.** A deleted recording or project is **removed from FUNG**: no FUNG screen, API, export or future backup can show or read it, and the files FUNG manages for it are deleted. This spec does **not** promise that the bytes cannot be recovered from the disk with forensic tools. §6.5 explains why, and OD-10 decides how far v1 goes.

Current-state facts (main `85c7c0e`, read-only inspection on 2026-12-03):

- `src-tauri/src/lib.rs` registers `create_project` and `list_projects`. It registers no rename, delete, archive or retention command for projects or recordings. `recording_review.rs` exposes only `desktop_recordings_list`, `desktop_recordings_release` and `desktop_recording_get`.
- `StudioHome.tsx` and `RecordingReview.tsx` have no rename or delete control.
- The ledger is the Genesis store at `<app_data>/genesisdb` (`genesis_adapter::schema()`, version 19 on main; PR #156 takes version 20). It holds relational tables, a native graph, segments and a `projection.sqlite`.
- Genesis foreign keys have **no `on_delete` clause**, and the projection runs `PRAGMA foreign_keys = ON`. A parent row cannot be deleted while a child row references it, so every purge must delete child rows first (§14).
- The legacy SQLite database `<app_data>/fung.db` is imported into Genesis once, at startup, when the marker `genesisdb/legacy-fung-sqlite-import-v1.complete` is missing (`lib.rs` around lines 1921–1936). The file is never removed afterwards, so a copy of pre-Genesis meetings stays on disk.
- `recordings` has no title column. A recording has no user-visible name today.
- `projects.name` exists. `create_project` also writes a `graph_nodes` row with `id = project_id` whose `label` is the project name.
- Project files live under `projects.storage_path`, which `create_project` sets to `<output_root>/projects/<project_id>` (`live/<rid>/chunks/`, `live/<rid>/sources/<source_id>/epoch-<n>/`, `imports/<rid>/`, `exports/`). Encrypted meeting assets live under `<data_root>/meeting-assets/{knowledge,people,voice}/`. Local diarization writes `<data_root>/diarization/<rid>/far-side.wav` and can leave it after a crash.
- Playback already refuses a `storage_path` that is not under a known output root (`desktop_playback.rs::project_custody_root`, around line 4785, using `recording_output::known_roots_from_config`).
- `scoped_fs` pins directory chains and opens files handle-relative, but has **no delete primitive**.
- Backups call `storage.export_backup` (`backup.rs` around line 407), which packs the **whole** Genesis ledger, plus the audio files the ledger names.
- `source_playback_lease::revoke_recording` and `latch_revoke_recording` already exist. `job_engine` has `cancel(job_id)`; cancellation is best effort.
- The voice identity P3a branch (PR #156, read at the time of writing; cite the PR, not a fixed head) already has a working pattern: preview with a token bound to the exact row set, `destroy_pending` → delete key → delete `.enc` file → `destroyed` tombstone, and a startup reconciler. Its contract says `delete_recording`: "recording_span samples from it are retired first; then the template is rebuilt from remaining samples or the profile is suspended(needs_reenrollment); a missing source never triggers a guessed rebuild", and `flag_off`: revoke, delete, shredding and the reconciler "always run, even with the feature flag off".
- D8 names "retention/revoke" as a deterministic policy domain. The Product MCP roadmap (W6) lists `fung.retention.preview/apply` as a future tool. No retention code exists.

## 3. Scope

### 3.1 In scope (v1)

| ID | Capability | Actor |
| --- | --- | --- |
| S1 | Rename a recording (new nullable `recordings.title`) | Desktop user, main window |
| S2 | Rename a project | Desktop user, main window |
| S3 | Delete one recording, with a preview of counts | Desktop user, main window |
| S4 | Delete a project and everything it owns, with a preview of counts | Desktop user, main window |
| S5 | Crash-safe purge: tombstone, then quiesce, then shred/delete files, then delete rows, then a reconciler that finishes interrupted work | Backend |
| S6 | Undo window (trash), **only if the owner picks it** in OD-1 | Desktop user |

### 3.2 Non-goals (v1)

- Automatic retention ("ลบอัตโนมัติหลัง N วัน"). The tombstone design supports it later; see OD-8.
- Delete or rename through the local HTTP API, LAN/FUNGWIRE, Product MCP, external MCP or the phone. Delete is **UI-only** in v1 (§7).
- Rewriting, re-encrypting or pruning existing backup archives (§6.4).
- Forensic erasure of disk sectors, SSD wear-levelled blocks or OS file-system journals.
- Recalling data already sent outside FUNG: tasks dispatched to Zuri/Trello/Notion, agent deliveries, cloud model calls, files the user saved elsewhere.
- Deleting one transcript segment, one speaker or a time range inside a recording.
- Bulk multi-select delete. v1 deletes one recording or one project per action.
- Renaming the project folder on disk. `storage_path` keeps the project UUID.

## 4. Rename

### 4.1 Rules

| Rule | Recording rename | Project rename |
| --- | --- | --- |
| Command | `recording_rename { projectId, recordingId, title }` | `project_rename { projectId, name }` |
| Storage | new nullable column `recordings.title`; `null` = show the default label (date and time, as today) | `projects.name` |
| Validation | Trim. 1–120 Unicode scalar values after trimming. No control characters. An empty string clears `title` back to `null`. | Trim. 1–120 Unicode scalar values. No control characters. Must not be empty (same as `create_project`). |
| Side effects in the same Genesis commit | `updated_at`; `graph_nodes` row `meeting:{recording_id}` gets the new label if it exists; `audit_events` row `recording.renamed` | `updated_at`; `graph_nodes` row with `id = project_id` gets the new label; `audit_events` row `project.renamed` |
| Audit payload | `{}`. Old and new names are **not** copied into the audit payload, because names can carry personal data. | `{}` |
| Allowed during capture | Yes. It changes metadata only. | Yes |
| Tombstoned target | `RECORDING_NOT_FOUND` | `PROJECT_NOT_FOUND` |
| Not changed | Files on disk, export file names already written, transcript text | Folder name on disk, exported files |
| Caller | Trusted main window only (`trusted_main_owner`), like `desktop_recording_get` | Same |

### 4.2 Schema

Add `recordings.title` as a nullable `Text` column in the next free Genesis schema version. PR #156 uses version 20, so this spec targets version 21; rebase onto whatever version is current when the work lands. Historical versions stay unchanged, as when `schema_v10` added `recordings.language`.

`RecordingRow` (recording_review.rs) gains `title: Option<String>`. `desktop_recordings_list` and `desktop_recording_get` return it.

## 5. Delete — data model

### 5.1 What a recording owns, and where it lives

The implementation must not keep this table as the only source of truth. Phase 2 adds the inventory tests T-INV-1 to T-INV-4 (§9). They fail when a table, JSON reference, file location or native graph entity can hold recording data and the purge plan does not cover it. The table is the inventory as of schema v19 plus PR #156.

| Group | Item | Where it lives | Link to the recording |
| --- | --- | --- | --- |
| Recording | `recordings` | Genesis relational | `id` |
| Capture audio | `audio_chunks`, `capture_sources`, `capture_source_chunks`, `mobile_recording_checkpoints`, `waveform_tiles`, `meeting_recording_cursors` | Genesis relational | `recording_id` |
| Capture audio files | chunk WAVs; routed source WAVs | `<project>/live/<rid>/chunks/`, `<project>/live/<rid>/sources/<source_id>/epoch-<n>/` | `audio_chunks.file_path`, directory name |
| Imported audio | the imported file | `<project>/imports/<rid>/` (`audio_custody::take_custody_of_import`), named by `recordings.canonical_audio_path` | directory name, `canonical_audio_path` |
| Diarization leftovers | `far-side.wav` and other work files | `<data_root>/diarization/<rid>/` (**outside the project folder**) | directory name |
| Transcript | `transcript_segments`, `transcript_refinement_proposals` (via `transcript_segment_id`), `transcript_revisions` (corrections), `transcript_projection`, `transcript_event_log` | Genesis relational | `recording_id` |
| Meeting session | `meeting_sessions`, `meeting_source_sessions`, `meeting_source_coverage`, `meeting_source_cursors`, `meeting_input_batches`, `meeting_control_events`, `meeting_session_contexts` | Genesis relational | `recording_id` / `meeting_session_id` |
| Private assets | `meeting_private_assets` reached through `meeting_session_contexts.private_context_asset_id` and through any agent or delivery payload ref | Rows in Genesis; ciphertext in `<data_root>/meeting-assets/`; keys in the OS keyring | FK / ref (parents: `projects`, `identity_vaults`; see §5.3) |
| Speakers in this recording | `speaker_turns`, `meeting_participant_sessions`, `meeting_participant_evidence`, `story_clips` (`source_recording_id`) | Genesis relational | `recording_id` |
| People links | `recording_participants`, `speaker_identity_links` | Genesis relational (ciphertext refs in the rows) | `recording_id` |
| Voice identity (PR #156) | `voice_identity_samples` with `source_kind = recording_span` | Genesis relational | Source ref is **ciphertext** (`source_ref_ciphertext_json`); finding it needs the owner session |
| AI output | `model_runs`; `summaries` and `intent_inferences` (via `model_run_id`) | Genesis relational. `intent_inferences` exists only in the legacy DDL and in `fung.db`; the purge handles it if the table exists. | `recording_id`, `model_run_id` |
| Knowledge graph (relational) | `graph_nodes` `meeting:{rid}`, `gx:{rid}:*`; `graph_edges` `gxe:{rid}:*` and any edge touching those nodes | Genesis relational | id prefix |
| Knowledge graph (native) | Native graph nodes and edges written next to relational rows (`genesis_adapter.rs` around lines 12840 and 12892: notes and graph edges) | Genesis native graph | node/edge id equal to the relational id |
| Tasks | `meeting_tasks`, `meeting_task_dispatches` | Genesis relational | `recording_id` |
| Agents and tools | `meeting_agent_grants`, `meeting_agent_runs`, `meeting_destinations`, `meeting_delivery_outbox`, `meeting_delivery_receipts`, `knowledge_evidence_bundles`, `meeting_tool_grants`, `external_tool_previews`, `external_tool_runs`, `external_tool_results`, `external_imports` | Genesis relational | `recording_id` / `meeting_session_id` / parent FK |
| Exports | `export_artifacts` rows for this recording (id prefix `audio-export:{pid}:{rid}:` and the transcript/task export ids), `source_export_bindings` | Rows in Genesis; files in `<project>/exports/` | id prefix / `recording_id` |
| Jobs | `jobs` whose `input_refs_json` or `output_refs_json` names the recording, and their `job_events` | Genesis relational | JSON ref |
| Delegated jobs | `delegated_jobs` whose `checkpoint_json` names the recording | Genesis relational | JSON ref |
| MCP replay data | `product_mcp_idempotency` rows whose `result_json` or `intent_json` names the recording | Genesis relational | JSON ref |
| Legacy copy | The recording's rows (recordings, chunks, segments, speakers, summaries, `intent_inferences`, exports) | `<app_data>/fung.db` | OD-11 |
| Audit | `audit_events` stay (project-scoped). One `recording.deleted` event is added (OD-14). | Genesis relational | — |

Project-scoped rows that a single recording delete **keeps**: `speakers` that other recordings still use, knowledge collections and documents, `notes`, `story_sequences`, `voice_profiles` (agent TTS voices), `effect_chains`, `task_destinations`, `audit_events`, and `participant_profiles` / `identity_vaults` (the People directory). A `speakers` row that no remaining row references after the purge is deleted in the same purge, because a speaker display name is personal data.

### 5.2 What a project owns

Everything in §5.1 for each of its recordings, and also:

| Item | Where it lives |
| --- | --- |
| Every row with `project_id = <project>`: `speakers`, `summaries`, `intent_inferences` (if present), `graph_nodes`, `graph_edges`, `notes`, `note_revisions`, `story_sequences`, `story_clips`, `story_revisions`, `speaker_timeline_revisions`, `voice_profiles`, `agent_voice_grants`, `agent_voice_sessions`, `effect_chains`, `effect_nodes`, `capability_grants`, `delegated_jobs`, `jobs`, `job_events`, `mutation_log`, `audit_events`, `task_destinations` | Genesis relational |
| Native graph nodes and edges for the project's notes and graph edges | Genesis native graph |
| `knowledge_collections` and their documents, versions, chunks, metric observations | Genesis relational; ciphertext in `<data_root>/meeting-assets/knowledge/*.enc` |
| `meeting_private_assets` with this `project_id` | Genesis relational; `<data_root>/meeting-assets/`; OS keyring |
| PR #156 voice tables with FK to `projects`: `voice_consents`, `voice_enrollment_sessions`, `voice_identity_samples`, `voice_identity_profiles` | Genesis relational; voice `.enc` files under `<data_root>/meeting-assets/voice/`; voice keys in the OS keyring (OD-7, OD-12) |
| `task_destinations` tokens | OS keyring (`credential_account`) |
| `product_mcp_grants` whose scope names the project (revoked; "all projects" grants are kept), and `product_mcp_idempotency` rows that name the project | Genesis relational |
| The project folder | `projects.storage_path`, only after the authority check in §5.5 |
| The `projects` row | Genesis relational, deleted last |

### 5.3 Deleted versus kept

| Data | Recording delete | Project delete |
| --- | --- | --- |
| Rows in §5.1 | Deleted | Deleted |
| Audio, import and source files inside the project folder | Deleted | Deleted, then the project folder is removed |
| `<data_root>/diarization/<rid>/` | Deleted | Deleted for each recording |
| Encrypted private assets | **Shredded, row kept as a tombstone** (below) | Shredded, then the tombstone rows are deleted with the project |
| Files in `<project>/exports/` created by FUNG | OD-2 (recommended: deleted) | Deleted with the folder |
| Files the user saved **outside** the project folder (Save As, copied, opened in another app) | **Untouched** | **Untouched** |
| People directory (`participant_profiles`, `identity_vaults`) | Kept. Only the links to this recording go. | Kept. The People directory is not project data. |
| Voice data (PR #156) | `recording_span` samples from this recording are retired first, per `lifecycle.delete_recording` | OD-7 and OD-12 |
| Legacy `fung.db` | OD-11 | OD-11 |
| Tasks already sent to Zuri/Trello/Notion, messages already delivered by an agent | Stay in the external system. The preview says how many. | Same |
| Backup archives already written | **Not rewritten** (§6.4) | **Not rewritten** |
| Copies on another device (the phone that recorded it, Google Drive backup) | Not touched in v1 | Not touched in v1 |
| `audit_events` | Kept, plus one `recording.deleted` event (OD-14) | Deleted with the project. The global deletion receipt remains (§5.4, OD-9). |

**Private-asset rows, one behaviour.** Every `meeting_private_assets` row in scope goes `active` → `destroy_pending` → key deleted → `.enc` deleted → `destroyed` with `retention_json = {"key_shredded": true}`. This is the PR #156 shred, generalised from voice purposes to all purposes. The `destroyed` row stays as a content-free tombstone while its `projects` row exists, because its parent FKs are `projects` and `identity_vaults` (`genesis_adapter.rs` around line 2204) and the reconciler needs it to stay idempotent. The row is deleted only in a project delete, as part of step 9, after it reached `destroyed`; the `identity_vaults` row is never deleted by this spec (the People directory is kept), so that FK never blocks the purge. A row is never deleted while it is in `pending`, `active` or `destroy_pending`.

### 5.4 New table: `deletion_tombstones`

One row per delete request. It has **no foreign key** to `recordings` or `projects`, because it must outlive them. After the purge it stays as a content-free receipt (OD-9).

| Column | Type | Notes |
| --- | --- | --- |
| `id` | Text | UUID |
| `target_kind` | Text | `recording` or `project` |
| `project_id` | Text | Plain UUID, no FK |
| `recording_id` | Text, nullable | Set for `recording` |
| `state` | Text | `trashed` (only with OD-1 B) → `purge_pending` → `purging` → `purged`; or `purge_failed` (retryable) |
| `requested_at` | Text | RFC 3339 |
| `purge_after` | Text, nullable | With trash: `requested_at` + N days |
| `preview_token` | Text | The token the user confirmed |
| `authorized_paths_json` | Json | The canonical directories that §5.5 authorised at commit time (project folder, `live/<rid>`, `imports/<rid>`, `diarization/<rid>`). Used by the reconciler; it never adds paths later. |
| `counts_json` | Json | Counts per group, as shown in the preview. No names, no text. |
| `kept_json` | Json | Counts of things kept (external tasks, files outside the folder). No paths. |
| `attempts` | Integer | Purge attempts |
| `last_error_code` | Text, nullable | A stable upper-case code only, never raw storage text (same rule as PR #156) |
| `updated_at` | Text | |

**Readers.** Every reader that lists or opens recordings or projects treats a target with a tombstone in any state other than `purged` as not existing: the recording list, `desktop_recording_get`, playback, meeting intelligence ask, search, graph, task views, local API, LAN, Product MCP, FUNGWIRE and mobile queries. Genesis filters are equality-only, so readers load the small set of live tombstones once and filter in memory. T-HIDE-1 checks every reader.

**Writers.** Every writer that creates or changes a row carrying a `recording_id` or `project_id`, or a file under a directory in §5.5, must reject an id that has a live tombstone with `RECORDING_NOT_FOUND` / `PROJECT_NOT_FOUND`. Genesis cannot make this check atomic with the write, so the check runs under the lifecycle fence in §5.6. This covers at least: job writers, live and routed capture writers, `mobile_capture_append_segment` (`mobile.rs` around line 485), FUNGWIRE resume and upload, the local API upload route, Zoom import, transcript and speaker edits, summary, graph and task writers, exports, and agent/tool runs. Without this, a late writer could recreate rows for a deleted recording. T-RES-1 checks each writer.

### 5.6 Lifecycle fence

Genesis has no conditional write: a relational mutation is only `Insert`, `Upsert`, `Update` or `Delete` (GenesisBlock `src/lib.rs` around line 2072). "Check the tombstone in the same commit" therefore cannot be built inside Genesis. The spec uses an app-level fence instead.

- **The fence.** An in-process `LifecycleFence` in `AppState` keeps one reader-writer lock per project id and per recording id (created on demand, dropped when unused). A recording lock is always taken after its project lock, never the other way round, to avoid deadlock.
- **Writers hold it shared.** A row writer takes the shared lock for its project and recording, checks the tombstone set, commits to Genesis, then releases. A **file writer** does the same around file creation: it takes the shared lock before it creates or opens for write any file under `live/<rid>`, `imports/<rid>`, `exports/` or `<data_root>/diarization/<rid>`, and holds it until the file handle is closed or the write is committed. This covers chunk and source WAV writers, `audio_custody::take_custody_of_import`, FUNGWIRE and local API uploads, the diarization work directory, and audio/transcript/task exports. A long-running writer (live capture, a streaming upload) re-acquires the shared lock per chunk, so it cannot starve a delete.
- **Delete holds it exclusive.** Preview recompute and tombstone insert (steps 1–3) run under the exclusive lock for the project and every recording in scope. The purge takes the exclusive lock again for steps 5, 8, 9 and the second step 8. While the exclusive lock is held, a writer waits a bounded time and then fails with `RECORDING_NOT_FOUND` if a tombstone now exists, or `RESOURCE_BUSY` if not.
- **Process scope.** The fence covers every writer in the Desktop process, including the local API, LAN, FUNGWIRE and MCP servers, which run inside it. A writer in another process (for example a diarization worker) never writes into FUNG directories directly; its output is committed by an in-process writer that holds the fence. T-FENCE-1 checks this.
- **After restart.** The fence is in memory. On startup the tombstone set is loaded before any writer, server or reconciler starts, so the first writer already sees it.

### 5.5 Path authority and the delete primitive

The ledger is not trusted to name directories to delete. A restored or imported ledger could carry a `storage_path` that points at, for example, the user's Documents folder.

**Authority check (at preview and again at commit).**

1. Read `storage_path` from the `projects` row. Reject it with `DELETE_PATH_DENIED` unless its canonical form is **exactly** `<canonical known output root>/projects/<project_id>`, for one root returned by `recording_output::known_roots_from_config(data_root)`. This is stricter than `desktop_playback.rs::project_custody_root`, which only requires a prefix.
2. The recording directories are then fixed names under that folder: `live/<rid>`, `imports/<rid>`, `exports/` (only the files named by this recording's export rows). `<rid>` and `<project_id>` must pass the existing opaque-id validation (no separators, no `..`).
3. Diarization leftovers: `<canonical data_root>/diarization/<rid>`, exactly.
4. Encrypted assets: `<canonical data_root>/meeting-assets/<kind>/<asset_id>.enc`, the custody paths PR #156 and `genesis_adapter` already use.
5. Any file named by a row (`audio_chunks.file_path`, `canonical_audio_path`, `export_artifacts.file_path`) is deleted only when it resolves inside one of the directories above. Anything else is counted as "kept, outside FUNG folder" and never touched.

If the check fails for the project folder, the delete is **blocked** (not downgraded to a partial delete), and the preview says so. The authorised directories are stored in `authorized_paths_json` at commit.

**Delete primitive (new, Phase 2).** Add a recursive delete to `scoped_fs` that:

- opens the authorised directory once and pins it as a handle, refusing a reparse point at every component of the path, as `scoped_fs` already does for reads;
- enumerates and deletes children **relative to that handle** (on Windows, handle-relative open with `FILE_FLAG_OPEN_REPARSE_POINT` and delete-on-close; on other platforms, `openat`/`unlinkat` with `O_NOFOLLOW`), never by re-joining string paths;
- refuses to descend into, or follow, a reparse point, junction or symlink found inside; it deletes the link entry itself only if it is inside the authorised directory, and never its target;
- deletes the pinned directory itself last;
- is idempotent: a missing directory or entry counts as done.

Non-Windows desktop builds without an equivalent guard keep delete disabled, the same rule PR #156 uses for voice files.

## 6. Delete — behavior

### 6.1 Preview

`recording_delete_preview { projectId, recordingId }` and `project_delete_preview { projectId }` are read-only. They return:

- counts per group: audio files and total bytes, transcript segments, corrections (transcript revisions), speakers that will be removed, summaries, tasks, exports inside the folder, encrypted private assets, people links, voice samples to retire (when the owner session is unlocked; otherwise `null` with a flag), running jobs that will be cancelled, recordings (project only);
- `kept`: tasks already sent outside, files outside the FUNG folder, the number of backup archives listed by `backup_list_archives` (without reading them), and whether `fung.db` will keep a copy (OD-11);
- `blockers`: codes from §6.3 and `DELETE_PATH_DENIED` from §5.5;
- `previewToken`: SHA-256 over the sorted `(table, id, revision or updated_at)` of every affected row, the sorted list of file paths and the authorised directories, truncated to 32 hex characters. This is the PR #156 `delete_preview_inner` construction.

Commit takes `{ ..., previewToken }`. If the recomputed token differs, it fails with `DELETE_PREVIEW_STALE` and the UI shows the new preview.

### 6.2 Commit and purge order

```
commit (one Genesis transaction)
  0. take the exclusive lifecycle fence (§5.6) for the project and every
     recording in scope; hold it through step 3
  1. recompute preview and the §5.5 authority check; token must match
                                                    -> else DELETE_PREVIEW_STALE / DELETE_PATH_DENIED
  2. check blockers (§6.3)                          -> else the blocker code
  3. insert deletion_tombstones(state = purge_pending | trashed,
                                authorized_paths_json)
     clear projects.active_recording_id if it points at the recording
     audit_events: recording.deleted / project.deleted (OD-14)
  -- from here every reader hides the target and every writer rejects it --

purge (background, also run by the reconciler; every step is idempotent)
  4. state = purging; attempts += 1
  5. quiesce (exclusive fence): latch_revoke_recording for every recording
     in scope, cancel jobs that name it, stop non-job writers (live and
     routed capture sessions, in-flight FUNGWIRE/local API uploads, import
     custody, diarization workers, export writers), invalidate
     review_registry snapshots that contain it,
     wait for leases and jobs to stop (bounded wait, then purge_failed with
     JOB_QUIESCE_TIMEOUT and retry later)
  6. voice: retire recording_span samples via the PR #156 hook
     (lifecycle.delete_recording); project delete runs OD-7 / OD-12.
     Runs whether or not the voice_identity flag is on (lifecycle.flag_off).
     Needs the owner session (OD-4, OD-13). If any PR #156 voice table
     exists and this build has no voice hook, step 2 already blocked the
     delete with VOICE_DELETE_HOOK_MISSING (§6.3).
  7. private assets (§5.3): destroy_pending -> delete key -> delete .enc
     -> destroyed; keyring tokens of task_destinations (project delete)
  8. files: handle-relative recursive delete (§5.5) of live/<rid>,
     imports/<rid>, in-folder export files, diarization/<rid>;
     project delete: the whole authorised project folder
  9. rows: delete child-first in bounded batches (ROW_CAP pages), in reverse
     topological order of the schema FK graph; native graph nodes and edges
     with the same ids; JSON-referencing rows (§5.1); project delete also
     deletes destroyed private-asset tombstones and the projects row
 9b. run step 8 again under the exclusive fence, to remove any file that a
     writer created between steps 5 and 9
 10. state = purged; counts_json final; Storage::compact();
     OD-10 projection step; OD-11 legacy fung.db step
```

Why this order:

- The tombstone comes first, so a crash at any later step leaves the target hidden and protected from writers, and the reconciler can finish it.
- Files go before rows, because the file list comes from the rows. If rows went first, a crash would leave files that nothing names.
- Keys go before ciphertext files, as in PR #156. Once the key is gone, a leftover `.enc` file cannot be read.
- Child rows go before parent rows, because Genesis enforces FKs without `on_delete` (§14).

### 6.3 Guards: capture, playback, jobs, locked data, backups

| Situation | Behavior | Code |
| --- | --- | --- |
| The recording is being captured (`live_capture_state` is not idle, or the recording is `recording`/`paused`, or a `recording.capture` job is active) | Block. The user must stop the recording first. | `CAPTURE_ACTIVE` |
| Project delete while any of its recordings is being captured | Block | `CAPTURE_ACTIVE` |
| Playback or waveform reading is open | Not a blocker. Step 5 revokes the lease; the player shows "บันทึกนี้ถูกลบแล้ว". | — |
| Processing jobs (transcribe, diarize, summary, export, graph) are queued or running | OD-5 (recommended: cancel). The writer rule in §5.4 rejects any late commit. | — |
| A job ignores cancel past the bounded wait | Purge stops at step 5 as `purge_failed`. The target stays hidden. The reconciler retries. | `JOB_QUIESCE_TIMEOUT` |
| Owner session locked and the scope contains people, voice or private-asset data | OD-4 (recommended: block). Without the session, step 6 cannot find `recording_span` samples, because their source ref is ciphertext. | `LOCAL_OWNER_LOCKED` |
| Another delete of the same target is in progress | Return the existing tombstone; do not start a second purge | `DELETE_IN_PROGRESS` |
| A backup or restore job is running | Block the commit until it finishes | `BACKUP_IN_PROGRESS` |
| Any tombstone is in `purging` | Backup and restore wait (or fail with `DELETE_IN_PROGRESS`) until the purge reaches `purged` or `purge_failed`, so an archive never holds a half-purged ledger | `DELETE_IN_PROGRESS` |
| Storage path fails §5.5 | Block | `DELETE_PATH_DENIED` |
| PR #156 voice tables exist in the schema, and this build does not include the P4 voice hook | Block recording and project delete. Otherwise a recording delete would orphan `recording_span` samples (breaking `lifecycle.delete_recording`), and the voice tables' FKs to `projects` would block a project delete half-way. | `VOICE_DELETE_HOOK_MISSING` |
| Target missing or already tombstoned | Not found | `RECORDING_NOT_FOUND` / `PROJECT_NOT_FOUND` |

### 6.4 Backups

- Existing backup archives (local `archives/` and Google Drive copies) are **not opened, rewritten or deleted**. They are encrypted bundles of the whole ledger; editing them would break their verified digest.
- A backup taken while a target is `trashed`, `purge_pending` or `purge_failed` **still contains it**: `storage.export_backup` packs the whole ledger, tombstoned rows included, and the audio inventory reads `audio_chunks` and `recordings` rows that have not been purged yet. The trash dialog and the backup dialog say so.
- A backup taken after a target reaches `purged` holds it **logically absent**: no live row, file or audio entry names it, and FUNG cannot show it after a restore. The archive still copies `projection.sqlite` byte for byte, so the deleted rows can remain in its free pages until OD-10 B or C applies (§6.5). The archive also contains the `deletion_tombstones` receipt (ids and counts only).
- Restoring an archive made before the delete brings the recording back. The delete dialog says so, and so does the restore dialog. Whether restore should re-apply later deletions is OD-6 (recommended: no).

### 6.5 Leftover bytes on disk

What the engine does (GenesisBlock at `41e026b`):

- `Storage::compact()` rewrites the WAL and drops dead rows from segments. Step 10 calls it.
- `projection.sqlite` has no `secure_delete` and is not `VACUUM`ed after deletes. Deleted rows stay in SQLite free pages until those pages are reused. `save_state` copies the projection byte for byte, so the free pages travel into saved state too.
- Deleted files go through the normal OS delete. Their sectors are not overwritten, and SSDs may keep old blocks.

Consequences for v1:

- UI copy says "ลบออกจาก FUNG แล้ว" and never "กู้คืนไม่ได้จากเครื่องนี้" or similar.
- Whether to also run `VACUUM` or `PRAGMA secure_delete` on the projection after a purge is OD-10. Either one needs a GenesisBlock change or a Genesis-owned maintenance call; FUNG must not open `projection.sqlite` directly.
- T-COMPACT-1 records what actually remains, so the copy stays honest.

### 6.6 Reconciler

Runs at startup (after the PR #156 voice reconciler, and whether or not the voice flag is on) and after each owner unlock:

1. For each tombstone in `purge_pending`, `purging` or `purge_failed`: run the purge from step 4. Every step is idempotent: deleting a missing row affects 0 rows (§14), and a missing file or directory counts as done.
2. For each `trashed` tombstone whose `purge_after` has passed: set `purge_pending` and purge (OD-1 B only). If the scope needs the owner session and the vault is locked, follow OD-13.
3. Delete only directories listed in a tombstone's `authorized_paths_json`, re-checked with §5.5. The reconciler never sweeps a directory that no tombstone names, so it cannot delete data from a newer restore or from another tool.
4. A failure stores a stable error code in `last_error_code` and leaves the target hidden. After 5 failed attempts the UI shows a notice with a retry button (`delete_retry { tombstoneId }`).

### 6.7 Undo

Depends on OD-1. With option B (trash), `trashed` targets are hidden everywhere except a "ถังขยะ" list, and writers reject them. `delete_restore { tombstoneId }` deletes the tombstone row if the state is still `trashed`; steps 4–10 have not run, so nothing else changed. "ลบถาวรตอนนี้" moves the tombstone to `purge_pending`. Jobs are cancelled when the target enters the trash and are not restarted on restore.

## 7. Exposure: local API, LAN, MCP, phone

- All new commands (`recording_rename`, `project_rename`, `recording_delete_preview`, `recording_delete_commit`, `project_delete_preview`, `project_delete_commit`, `delete_retry` and, with OD-1 B, `delete_restore` and `trash_list`) are Tauri commands for the trusted main window only.
- They are **not** routed by `local_api.rs`, the LAN listener, FUNGWIRE, Product MCP, external MCP or the mobile bridge. The Product MCP scope `data.delete` stays future-gated, as `contracts/product-mcp-v2.yaml` already says ("deletion" is in `future_gated_families`). `fung.retention.preview/apply` (roadmap W6) may reuse §6 later, under its own contract and approval.
- Read routes on those surfaces hide tombstoned targets, and write routes (local API upload, FUNGWIRE resume, mobile append) reject them (§5.4). A `GET /recordings/<id>/...` for a tombstoned recording returns the same 404 as an unknown id.

## 8. Thai UX copy (drafts)

Draft text for review by the owner. Final wording follows the design system. The copy says "ลบออกจาก FUNG"; it never claims the data cannot be recovered from the disk (§6.5).

| Place | Draft |
| --- | --- |
| Menu items | "เปลี่ยนชื่อ" · "ลบบันทึกนี้" · "ลบโครงการ" |
| Rename field | Label "ชื่อบันทึก" / "ชื่อโครงการ"; hint "ไม่เกิน 120 ตัวอักษร"; error "กรุณาใส่ชื่อ" / "ชื่อยาวเกินไป" |
| Delete recording dialog title | "ลบบันทึก "{ชื่อ}" ออกจาก FUNG ใช่ไหม" |
| Delete recording body (no trash) | "จะลบเสียง {n} ไฟล์ ({ขนาด}), ถอดความ {n} ช่วง, การแก้ไข {n} รายการ, สรุป {n} รายการ, งาน {n} รายการ และไฟล์ส่งออกในโฟลเดอร์ FUNG {n} ไฟล์ออกจาก FUNG **ลบแล้วกู้คืนในแอปไม่ได้ ยกเว้นกู้คืนจากข้อมูลสำรองที่ทำไว้ก่อนลบ**" |
| Delete recording body (trash, OD-1 B) | "บันทึกนี้จะย้ายไปถังขยะ และถูกลบออกจาก FUNG ใน {N} วัน กู้คืนได้จนถึงวันนั้น ระหว่างนี้ข้อมูลสำรองที่ทำขึ้นใหม่ยังมีบันทึกนี้อยู่" |
| What stays | "สิ่งที่ยังอยู่: ไฟล์ที่คุณบันทึกไว้นอกโฟลเดอร์ FUNG, งาน {n} รายการที่ส่งไป {ปลายทาง} แล้ว, และข้อมูลสำรองที่ทำไว้ก่อนหน้านี้ ({n} ชุด) ถ้ากู้คืนข้อมูลสำรองเหล่านั้น บันทึกนี้จะกลับมา" |
| Disk note (small print) | "FUNG ลบไฟล์และข้อมูลด้วยวิธีปกติของระบบ ไม่ได้เขียนทับพื้นที่บนดิสก์" |
| People | "รายชื่อบุคคลยังอยู่ จะลบเฉพาะการเชื่อมโยงผู้พูดในบันทึกนี้" |
| Running jobs | "งานประมวลผล {n} งานของบันทึกนี้จะถูกยกเลิก" |
| Buttons | "ลบถาวร" (destructive) · "ยกเลิก"; with trash: "ย้ายไปถังขยะ" |
| Project dialog | "ลบโครงการ "{ชื่อ}" และบันทึกทั้งหมด {n} รายการออกจาก FUNG" + "พิมพ์ชื่อโครงการเพื่อยืนยัน" (OD-3) |
| Blocker: capture | "กำลังบันทึกอยู่ หยุดบันทึกก่อนแล้วลองอีกครั้ง" |
| Blocker: locked | "ปลดล็อกข้อมูลบุคคลก่อน เพื่อให้ลบข้อมูลเสียงและการเชื่อมโยงบุคคลได้ครบ" |
| Blocker: backup | "กำลังสำรองหรือกู้คืนข้อมูลอยู่ ลองอีกครั้งเมื่อเสร็จ" |
| Blocker: voice hook | "ยังลบบันทึกที่อาจใช้จำเสียงไม่ได้ในเวอร์ชันนี้ อัปเดต FUNG แล้วลองอีกครั้ง" |
| Blocker: path | "ตำแหน่งโฟลเดอร์ของโครงการนี้ไม่อยู่ในที่เก็บของ FUNG จึงลบให้ไม่ได้ ตรวจการตั้งค่าที่เก็บไฟล์ก่อน" |
| Stale preview | "ข้อมูลของบันทึกนี้เปลี่ยนไประหว่างนั้น ตรวจรายการอีกครั้งก่อนลบ" |
| In progress | "กำลังลบ… ปิดแอปได้ ระบบจะลบต่อให้เมื่อเปิดครั้งถัดไป" |
| Done | "ลบ "{ชื่อ}" ออกจาก FUNG แล้ว" |
| Failed, retrying | "ลบไม่ครบ ระบบจะลองใหม่อัตโนมัติ" + button "ลองอีกครั้ง" |
| Trash waiting for unlock (OD-13) | "มีรายการในถังขยะที่ครบกำหนดลบ ปลดล็อกข้อมูลบุคคลเพื่อลบให้เสร็จ" |
| Player after delete | "บันทึกนี้ถูกลบแล้ว" |
| Restore dialog note | "ข้อมูลสำรองนี้อาจมีบันทึกที่คุณลบไปแล้ว ถ้ากู้คืน บันทึกเหล่านั้นจะกลับมา" |

Accessibility: the dialog moves focus to "ยกเลิก" first; the destructive button is not the default for Enter; counts are plain text, not colour only.

## 9. Test list

Unit and integration tests (Rust, temp Genesis store), plus UI tests.

| ID | Test |
| --- | --- |
| T-REN-1 | Recording rename trims, enforces 1–120 characters, rejects control characters; an empty string clears `title` to `null` |
| T-REN-2 | Project rename updates `projects.name`, the project graph node label and `updated_at` in one commit; folder path unchanged |
| T-REN-3 | Rename audit events carry no old or new name |
| T-REN-4 | Rename works during an active capture and does not disturb it |
| T-REN-5 | Rename of a tombstoned target returns not-found |
| T-INV-1 | Schema walk: every table with `recording_id`, `project_id`, `meeting_session_id` or an FK path to `recordings`/`projects` is in the purge plan; a new such table without a plan entry fails the test |
| T-INV-2 | JSON refs: a fixture puts the recording id into `jobs.input_refs_json`/`output_refs_json`, `delegated_jobs.checkpoint_json`, `product_mcp_idempotency.result_json`/`intent_json`; after purge no row in any table contains the id in any JSON column (full scan of the fixture store) |
| T-INV-3 | Files: after purge, no file or directory under the output root, `<data_root>/diarization/` or `<data_root>/meeting-assets/` has the recording id in its path, except files outside FUNG folders that the preview reported as kept |
| T-INV-4 | Native graph: after purge, the native graph has no node or edge whose id or props reference the recording or project |
| T-INV-5 | Legacy `fung.db` follows OD-11 (deleted, or reported as kept in the preview) |
| T-PRE-1 | Preview counts match the rows and files seeded in a fixture recording |
| T-PRE-2 | Token changes when a chunk, transcript revision or task is added; commit with the old token returns `DELETE_PREVIEW_STALE` and deletes nothing |
| T-PRE-3 | Preview reports files outside the project folder as kept |
| T-PATH-1 | `storage_path` pointing at a folder outside the known roots, at a known root itself, at `<root>/projects`, or at `<root>/projects/<other_id>` blocks with `DELETE_PATH_DENIED` and touches nothing |
| T-PATH-2 | A junction or symlink inside `live/<rid>` pointing at an outside folder: the link entry is removed, the target folder is byte-identical afterwards |
| T-PATH-3 | A reparse point anywhere in the authorised path chain blocks the delete |
| T-PATH-4 | A ledger file path with `..` or an absolute path outside the folder is never deleted |
| T-DEL-1 | Recording delete removes every item in §5.1, its files and in-folder exports; other recordings in the project are byte-identical before and after |
| T-DEL-2 | Speakers used only by the deleted recording are removed; shared speakers stay |
| T-DEL-3 | Project delete removes every item in §5.2, keyring tokens of `task_destinations`, encrypted knowledge assets and the project folder; other projects unchanged |
| T-DEL-4 | People directory rows survive both deletes; only links go |
| T-DEL-5 | Private assets end as `destroyed` + `key_shredded: true` after a recording delete, and are gone after a project delete; no row is deleted before `destroyed` |
| T-FENCE-1 | With the exclusive fence held, every row and file writer waits or fails; after commit it fails with not-found. A writer that started before step 0 finishes before step 3 commits. No writer outside the Desktop process writes into a FUNG directory. |
| T-FILE-1 | A file writer racing the purge (chunk WAV, import custody, upload, diarization work file, export) leaves no file after step 9b |
| T-RES-1 | Each writer in §5.4 (job, live, routed, `mobile_capture_append_segment`, FUNGWIRE resume, local API upload, Zoom import, transcript/speaker edits, summary, graph, tasks, exports, agent runs) fails for a tombstoned recording and writes nothing |
| T-CRASH-1..n | Fault injection after each of steps 3–10: restart runs the reconciler; the end state equals an uninterrupted purge; the target is hidden and write-protected at every point after step 3 |
| T-CRASH-key | Crash between key deletion and `.enc` deletion: the reconciler deletes the file and marks `destroyed` |
| T-IDEM-1 | Running the purge twice, or resuming from any step, deletes 0 extra rows and reports no error |
| T-GUARD-1 | Active capture blocks with `CAPTURE_ACTIVE`; nothing changes |
| T-GUARD-2 | Running transcribe job is cancelled; its late commit is rejected |
| T-GUARD-3 | Open playback lease is revoked; the next read fails closed |
| T-GUARD-4 | Owner locked with people data in scope follows OD-4 |
| T-GUARD-5 | Backup running blocks the commit with `BACKUP_IN_PROGRESS`; a backup requested while a tombstone is `purging` waits or fails |
| T-BACKUP-1 | A backup taken while a target is `trashed` or `purge_pending` contains it as live rows (documents §6.4). One taken after `purged` restores with the target logically absent: no live row, file or audio entry, and no FUNG surface shows it. The test does not assert anything about free pages (§6.5, OD-10). |
| T-VOICE-1 | With PR #156 merged: `recording_span` samples are retired and the template is rebuilt or the profile suspended, per `lifecycle.delete_recording` |
| T-VOICE-2 | Same as T-VOICE-1 with the `voice_identity` flag off (`lifecycle.flag_off`) |
| T-HIDE-1 | Every reader (list, get, playback, ask, search, graph, tasks, local API, LAN, Product MCP, FUNGWIRE, mobile query) hides a `purge_pending` target |
| T-API-1 | No delete or rename route exists on local API, LAN, FUNGWIRE or Product MCP; `DELETE` stays 405 |
| T-COMPACT-1 | After purge and `compact()`, a byte scan of segments finds no fixture transcript text; the scan of `projection.sqlite` result is recorded as evidence for OD-10 and the UI copy |
| T-TRASH-1..3 | (OD-1 B only) trash hides the target; restore brings it back unchanged; `purge_after` expiry purges it |
| T-TRASH-4 | (OD-1 B only) expiry while the vault is locked follows OD-13 |
| T-UI-1 | Dialog shows counts, kept items and backup warning; focus starts on "ยกเลิก"; Enter does not delete |
| T-UI-2 | Project delete requires typing the name (OD-3) |

Verification commands follow the repository's existing Rust and Node test commands. Results go to `docs/verification/`; source tests are not device or UAT evidence.

## 10. Owner decisions

Each item needs an owner answer before Phase 2 starts. The recommended default is in bold.

| ID | Decision | Options | Recommended default |
| --- | --- | --- | --- |
| OD-1 | Undo after delete | A. None: purge right away, with preview and a strong confirm. B. Trash for N days, then automatic purge, with "ลบถาวรตอนนี้". C. Trash that is emptied only by hand. | **B with N = 7 days.** A misclick can destroy an hour-long meeting, and backups cannot restore one recording. Seven days keeps the privacy delay short. C leaves data on disk indefinitely. |
| OD-2 | FUNG-created exports inside `<project>/exports/` on recording delete | A. Delete them. B. Keep them. | **A.** They sit in FUNG's own folder and come from the deleted meeting. Files outside the folder are always kept. |
| OD-3 | Confirmation strength | A. One confirm for both. B. One confirm for a recording; type the project name for a project. | **B.** |
| OD-4 | Owner session locked and people/voice/private data in scope | A. Block until unlock. B. Delete the rest now and finish voice retirement at the next unlock. | **A.** B leaves voice templates built from a deleted meeting live until an unlock that may never come. |
| OD-5 | Running processing jobs | A. Cancel them as part of delete. B. Block until they finish. | **A**, with the count shown in the preview. Active capture always blocks. |
| OD-6 | Restoring a backup made before a delete | A. Restore exactly what the archive holds; warn in both dialogs. B. Keep a deletion ledger outside the archive and re-delete after restore. | **A.** B conflicts with what a user expects from "restore" and adds a second source of truth. |
| OD-7 | Voice profiles (PR #156) whose `project_id` is the deleted project | A. Run the PR #156 lineage revoke and delete cascade. B. Block project delete until the user deletes voice profiles in People settings. | **A**, counted in the preview. Needs PR #156 merged. |
| OD-8 | Automatic retention ("ลบบันทึกที่เก่ากว่า N วัน") in v1 | A. Not in v1. B. In v1. | **A.** Ship manual delete first; reuse the tombstone and purge for D8 retention and `fung.retention.preview/apply` later. |
| OD-9 | Deletion receipt after purge | A. Keep the `deletion_tombstones` row (ids, time, counts, no content). B. Remove it after purge. | **A.** It proves the purge finished and keeps the reconciler idempotent. |
| OD-10 | Free pages in `projection.sqlite` after a purge | A. Nothing extra; copy says "removed from FUNG" (§6.5). B. Enable `PRAGMA secure_delete` on the projection (every later delete overwrites freed bytes; cost: slower deletes and more write I/O for all Genesis deletes, a GenesisBlock change). C. Run a full `VACUUM` after each purge (cost: rewrites the whole projection, needs free disk space about the size of the projection, blocks Genesis writes for its duration, which can be seconds to minutes on a large store; a GenesisBlock maintenance API). D. B now, C on demand from Settings. | **A for v1, then B** once GenesisBlock exposes it and a benchmark shows the delete cost is acceptable. C blocks the app on large stores; with B in place, it adds little. |
| OD-11 | Legacy `<app_data>/fung.db` | A. Leave it; the preview lists it as kept. B. On the first delete (or the first startup after this release), delete `fung.db` entirely once the import marker exists and Genesis holds the import. C. Remove only the deleted recording's rows from `fung.db`. | **B**, with a one-line notice. The file is a superseded copy of every pre-Genesis meeting; keeping it defeats any delete. C means maintaining a second purge for a dead schema. Rollback to a pre-Genesis app version is already unsupported once the marker exists. |
| OD-12 | Voice consent records (`voice_consents`, `voice_enrollment_sessions`) on project delete | A. Delete them with the project, after the OD-7 revoke; the deletion receipt keeps the count of revoked consents. B. Keep them as consent evidence (needs their FK to `projects` removed in a PR #156 schema change). | **A.** Their FK to `projects` makes B a schema change in an open PR; the receipt count keeps evidence that consent was revoked. Revisit if a legal hold need appears. |
| OD-13 | Trash expiry while the vault is locked | A. Keep the target in `purge_pending` (hidden, write-protected) and purge everything at the next unlock; show a notice. B. Purge everything except the voice and people steps now; finish those at the next unlock. | **A**, consistent with OD-4 A. |
| OD-14 | May `audit_events` keep the deleted recording's id | A. Yes: `recording.deleted` stores the recording UUID and counts, never names or text. B. No: store only counts. | **A.** A UUID carries no meeting content and lets the audit trail match the deletion receipt. |

## 11. Risks

| ID | Risk | Mitigation |
| --- | --- | --- |
| R1 | A table, JSON ref, file location or native graph entity added later is not covered, so data survives, or an FK blocks the purge | T-INV-1 to T-INV-4; order computed from the FK graph |
| R2 | Deleted bytes survive in `projection.sqlite` free pages, OS file deletes or SSD blocks | §6.5 wording, OD-10, T-COMPACT-1; UI copy never overclaims |
| R3 | A reader forgets the tombstone filter and shows a deleted meeting (or serves its audio on the LAN) | One shared filter helper; T-HIDE-1 covers each surface |
| R4 | A restored or edited ledger points `storage_path` at a user folder, and project delete removes it | Exact-path authority check (§5.5), block on mismatch, T-PATH-1 |
| R5 | A link inside a FUNG folder redirects the delete outside | Handle-relative delete that never follows links, T-PATH-2/3 |
| R6 | A late writer (job, capture, phone, FUNGWIRE, upload) recreates rows or files for a deleted recording | Lifecycle fence (§5.6), writer rule (§5.4), step 9b, T-FENCE-1, T-FILE-1, T-RES-1 |
| R13 | The fence is in memory only; a writer that bypasses `AppState` is not fenced | All writers go through `AppState`; T-FENCE-1; code review checklist in P2b |
| R7 | Crash leaves keys or ciphertext behind | Key first, reconciler, T-CRASH-key |
| R8 | User expects deletion from backups, phone, `fung.db` or external trackers | Preview `kept` section, OD-11, copy in §8 |
| R9 | A backup captures a half-purged ledger | Backup lock covers commit and `purging` (§6.3) |
| R10 | Conflict with PR #156 (schema version, shred helper, reconciler order) | Next free schema version; reuse the shred; voice reconciler first |
| R11 | Large recordings make the purge slow or hit `ROW_CAP` | Paged deletes, background purge, progress in the tombstone |
| R12 | A lost update between two renames | Accepted: last write wins on a single field |

## 12. Proposed requirement IDs

Proposed only. Register them after approval.

| ID | Requirement |
| --- | --- |
| FR-124 | The user can rename a recording and a project from the Desktop main window (§4). |
| FR-125 | The user sees a preview with counts, kept items and blockers before any delete (§6.1). |
| FR-126 | Deleting a recording removes it and everything it owns from FUNG, except the kept items in §5.3 (§5.1, §6.2). |
| FR-127 | Deleting a project removes all of its recordings and project-scoped data from FUNG (§5.2). |
| FR-128 | An interrupted delete finishes after restart; the target stays hidden and write-protected in the meantime (§5.4, §5.6, §6.2, §6.6). |
| FR-129 | Delete and rename are not reachable through local API, LAN, FUNGWIRE, Product MCP or the phone in v1 (§7). |
| NFR-111 | Delete never removes a file or directory outside the authorised FUNG directories of §5.5. |

## 13. Phased plan

Each phase gets its own plan under `docs/plans/` per master plan §9, a feature branch from green `main`, and review before merge.

| Phase | Content | Depends on | Exit gate |
| --- | --- | --- | --- |
| P0 | Owner answers §10; spec status moves to `beta`; FR IDs registered | — | Owner approval recorded in §1 |
| P1 | Rename: schema column `recordings.title`, `recording_rename`, `project_rename`, UI in StudioHome/project list and RecordingReview, T-REN-* | P0 | Tests pass; no delete code yet |
| P2a | Recording delete core: `scoped_fs` recursive delete and path authority (§5.5); `deletion_tombstones`; lifecycle fence (§5.6) with the delete side and the capture, import and job writers; preview, commit, purge including step 9b, reconciler, guards, backup lock, `VOICE_DELETE_HOOK_MISSING` guard; OD-11 step; UI dialog; trash if OD-1 B; T-INV, T-PRE, T-PATH, T-DEL-1/2/4/5, T-CRASH, T-IDEM, T-GUARD, T-BACKUP, T-COMPACT | P1 | Listed tests pass; §8 copy matches the T-COMPACT-1 evidence. **Not released to users until P2b passes.** |
| P2b | Reader and writer hardening: tombstone filter on every reader (list, get, playback, ask, search, graph, tasks, local API, LAN, FUNGWIRE, Product MCP, mobile); fence and rejection on every remaining row and file writer (mobile append, FUNGWIRE resume and upload, local API upload, Zoom import, transcript/speaker edits, summary, graph, tasks, exports, agent/tool runs); T-HIDE-1, T-RES-1, T-FENCE-1, T-FILE-1, T-API-1 | P2a | Listed tests pass; writer list enumerated from source and reviewed |
| P3 | Project delete: project-scoped purge, keyring cleanup, MCP grant revoke, folder removal, typed confirm; T-DEL-3, T-UI-2 | P2b | Tests pass |
| P4 | Voice integration: call the PR #156 `delete_recording` hook in step 6, OD-7 and OD-12 cascade; remove the `VOICE_DELETE_HOOK_MISSING` block; T-VOICE-1/2 | PR #156 merged; P2b | Tests pass with the voice flag on and off |
| P5 (optional) | OD-10 B/C, after a GenesisBlock change | OD-10, GenesisBlock owner | Benchmark and T-COMPACT-1 on projection |
| Later | D8 automatic retention and `fung.retention.preview/apply` on top of §6, under their own contract | OD-8, Product MCP W6 | Separate approval |

**Voice ordering choice.** Delete is **blocked with `VOICE_DELETE_HOOK_MISSING`** whenever PR #156 voice tables exist and the P4 hook is not in the build, instead of making P4 a prerequisite of P2. Why: delete is a privacy feature and should not wait for an open PR. Before PR #156 merges, no voice tables exist and delete works fully. If PR #156 merges first, users with voice tables get a clear block rather than orphaned samples or a project delete that stops half-way on a foreign key; P4 then lifts it. Step 6 is skipped only when no voice tables exist.

## 14. Agent self-review (not approval)

An agent wrote this spec, revised it after an independent review on 2026-12-03, and checked it against source. This is not owner approval and not an independent review.

Resolved with source references:

- **Child-first deletion is required.** Genesis `RelationalForeignKey` has no `on_delete` field (`genesis_adapter.rs::fk` builds only columns and the referenced table), and the engine opens the projection with `PRAGMA foreign_keys = ON` (GenesisBlock `41e026b`, `src/lib.rs` around line 9347).
- **Retry is idempotent for rows.** A relational `Delete` mutation is keyed by the full primary key (`src/lib.rs` around line 10366); deleting a missing row affects 0 rows and is not an error.
- **Backups include tombstoned data.** `backup.rs` around line 407 calls `storage.export_backup`, which exports the whole ledger.
- **Compaction limits.** `Storage::compact()` rewrites the WAL and drops dead rows from segments; `projection.sqlite` has no `secure_delete` or post-delete `VACUUM`, and `save_state` copies it byte for byte (§6.5).
- **Legacy copy.** `fung.db` is imported once and never removed (`lib.rs` around lines 1921–1936).
- **Path authority precedent.** `desktop_playback.rs::project_custody_root` (around line 4785) checks known output roots; §5.5 tightens this to an exact match.
- **PR #156 tables.** `voice_consents`, `voice_enrollment_sessions`, `voice_identity_samples` and `voice_identity_profiles` have an FK to `projects` (PR #156 branch as read on 2026-12-03).

Still open (to be settled in Phase 2):

- Whether any `knowledge_documents` row is derived from a single recording's transcript (check the knowledge writers; T-INV-1/2 will catch it if so).
- The full writer list for §5.4 and §5.6; P2b must enumerate row and file writers from source, not from this document.
- **Resolved:** Genesis has no conditional write (`RelationalMutationKind` is `Insert`, `Upsert`, `Update`, `Delete`; GenesisBlock `src/lib.rs` around line 2072), hence the app-level fence in §5.6.
- Whether GenesisBlock can delete native graph entities in the same transaction as relational rows; if not, step 9 needs its own idempotent sub-step.
- PR #156 is not merged. §6.2 step 6, OD-7 and OD-12 assume its current contract text.
