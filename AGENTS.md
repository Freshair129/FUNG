# FUNG — Agent Entry Point

Read in this order:

1. `docs/plans/2026-08-09-fung-master-implementation-plan.md` — roadmap, phase gates, automation protocol
2. `docs/Desktop/ARCHITECTURE.md` — system architecture
3. `docs/Mobile/IMPLEMENTATION_STATUS.md` — mobile ground truth (evidence-based)
4. `docs/Desktop/08-real-progress.md` — desktop ground truth
5. `docs/CONTRIBUTING.md` — document placement, lifecycle, metadata, and evidence standard

Rules of engagement live in §9 of the master plan.

## Feature map (where to look)

Added 2026-12-07 by an agent from a read-only pass; not run, except where the
last column says tests were run. Paths are under
`src-tauri/src/` unless stated. "Read" means the code body was read; "name only"
means the file was located by name and its contents were not read. An exact-word
grep can miss a feature that uses another name (a keyword search for "nudge"
missed `meeting_intel.rs`), so search the "also called" column too. Update this
table when a feature moves or is renamed.

| Feature | Where | Also called / search for | Known via |
|---|---|---|---|
| Live capture and local transcription | `live_meeting.rs` (`live_meeting_start` 5184, `live_meeting_stop` 5625; 8 s chunks, Whisper worker, revisioned commits) | live, chunk, revision, `live-transcript-v2`, `live-segment` | read in full |
| Live decoding only with GPU profile | `live_meeting.rs` ~1102 (`initialize_capture_decoder`); CPU mode transcribes after stop | profile, CUDA, catch-up | read |
| Revision scheduler primitives | `live_transcript.rs` (`#![allow(dead_code)]` at top) | rolling window, commit candidate | head only |
| Live topic card (automatic, every 45 s) | `meeting_intel.rs` (`spawn_topic_tracker` 51, `TOPIC_INTERVAL` 28; started at `live_meeting.rs:5531`; emits `live-topic`) | topic tracker, open points, action items | read (tracker only) |
| Summary/intent LLM endpoint (topic card, ask, summaries, graph build) | `graph_build.rs` (`llm_provider_config` 234; loopback-only check `require_loopback_llm_endpoint` 212; `llm_endpoint_client` 344 follows no redirect and uses no proxy; `call_llm` 354); row `ollama-summary-intent` seeded in `lib.rs` ~1890; cloud fallback only for graph extraction (`cloud_executor.rs`, `graph_build.rs` ~681) | provider, Ollama endpoint, `model_providers`, loopback, redirect | read; unit tests run |
| Talk time by capture channel (share, longest stretch, overlap count) | `src/lib/liveTalkMetrics.ts` (`computeTalkMetrics`, `channelOfStoredSegment`, `TALK_METRICS_FORMULA_VERSION`); card in `src/components/desktop/LiveWorkspace.tsx` ~1834 (`live-talk-title`), hidden while any segment's channel is unknown; stored segments report their channel through `live_meeting.rs` (`capture_channel_for_speaker_key` 3522) and `lib.rs` (`transcript_view` 6221, field `captureChannel`); tests `tests/liveTalkMetrics.test.mjs` | talk ratio, mic share, talk metrics, `captureChannel`, `unknownChannelCount` | read; unit tests run; not seen in the running app |
| Post-meeting queue (speakers, summary, export) | `meeting_intel.rs` (`queue_post_meeting` 1238, called at `live_meeting.rs:3503`) | post-meeting, summary | grep |
| Meeting agent: ask, modes, status | `lib.rs` (`meeting_agent_start` 4589, `set_policy` 4664, `meeting_agent_ask` 4878; observe hook `observe_committed_meeting_agent_transcript_event` 4487) | agent, draft, observe, grant | read |
| Agent state machine | `meeting_agent.rs` (modes incl. `ProactiveBounded`, tests only; commands accept `off`/`observe`/`draft`) | proactive, cooldown, allowed topics | head and tests |
| Agent local model | `meeting_agent_model.rs` (Ollama, `ollama-summary-intent`) | model proposal, cited draft | head |
| Agent delivery approval | `meeting_delivery.rs`; `lib.rs` (`preview_delivery` 5240, `approve_delivery` 5366); ends at `approved_local_only` | outbox, receipt, approval | head and `lib.rs` |
| Meeting knowledge (collections, import, metrics) | `meeting_knowledge.rs`, `meeting_knowledge_windows.rs`; `lib.rs` (`meeting_knowledge_collection_create` 3681) | collections, retrieval, evidence | name only |
| MCP tools during a meeting (preview then confirm) | `external_mcp_commands.rs` (`meeting_tool_suggest` 1402, `meeting_tool_execute` 1426); UI `src/components/ExternalMeetingToolsPanel.tsx` | tool suggest, grant (15 min) | read |
| MCP client / MCP server | `external_mcp.rs`, `external_mcp_transport.rs` / `product_mcp.rs`, `product_mcp/`, `product_mcp_transport.rs`; contracts `contracts/product-mcp-v2.yaml`, `local-mcp-v1.yaml` | connector, product MCP | name only |
| Meeting tasks and export | `meeting_tasks.rs`, `meeting_task_manager.rs`, `task_export.rs`, `task_dispatch.rs`, `task_trackers.rs` | confirm, assign, CSV, Minute of Note, Zuri, Trello, Notion | name only |
| Speaker separation and identity | `diarization*.rs`, `local_diarization.rs`, `speaker_merge.rs`, `voice_identity.rs` | diarization add-on, voice P0 to P3b | name only |
| Routed / per-source capture | `routed_*.rs`, `capture_routing*.rs`, `capture_source_*.rs`, `live_system_audio.rs`, `live_application_audio.rs` | custody, lease, PID, endpoint | name only |
| Capture safety: no sleep while recording, ask before closing, disk space | `power_guard.rs` (`AwakeHold`, owned by `NativeCaptureGuard` in `recording_review.rs`); `lib.rs` (`handle_main_close_requested`, `recording_close_decision`, `close_when_recording_is_final`); `disk_guard.rs` (thresholds, `ensure_can_start_recording`, `ensure_room_for`, `copy_with_room`) | sleep, power request, close dialog, low disk, disk full, CAP-01 to CAP-03 | unit-tested; sleep block and close dialog seen in the running app, disk limits not |
| Log on disk and diagnostics export | `logging.rs` (`log_line!`, `redact`, `external_text`); `diagnostics.rs` (`export_diagnostics`); button in `src/components/SettingsPanel.tsx` | diagnostics zip, redaction, fung.log, panic, ENG-07 | unit-tested; export run in the app |
| Recovery screen for render errors | `src/components/RootErrorBoundary.tsx` (mounted in `src/main.tsx`); `diagnostics.rs` (`log_ui_error`, `open_logs_folder`) | error boundary, blank window, ENG-08 | unit-tested; screen seen in the running app |
| Audio export (WAV/MP3 per channel or source) | `audio_export.rs` (`render_source_audio_channels`, `render_routed_source_audio_channels`); streams through `local_api.rs` (`stitch_wav_into`, `MAX_WAV_DATA_BYTES`); `scripts/transcode_audio.py` | export cap, 512 MiB, 4 GiB, CAP-04 | read; unit tests run |
| Backup and recovery | `backup*.rs`, `filesystem_backup.rs`, `recovery.rs`, `live_meeting.rs` ~4948 (`recover_stale_capture`) | committed prefix, crash | `recover_stale_capture` read, rest name only |
| Storage layer | `genesis_adapter.rs`, `contracts/genesisblockdb-entities-v1.yaml` | GenesisBlockDB, Genesis | name only |
| Local API, CLI, cloud | `local_api.rs`, `bin/fung-cli.rs`, `cloud_*.rs`, `fungwire*.rs` | fung-cli, Supabase, wire | name only |
| Mobile | `mobile.rs`, `src-tauri/mobile/`, `docs/Mobile/IMPLEMENTATION_STATUS.md` | Android, APK | name only |
| Zoom ingestion | `zoom_sync.rs` | Zoom | name only |
| Frontend commands for the agent | `src/lib/meetingIntelligence.ts` (`invoke("meeting_agent_*")` ~758 to 769; `AgentMode` 414), `src/components/MeetingIntelligencePanel.tsx` | panel | grep |
| Frontend live start/stop | `src/tauri.ts` (`live_meeting_start` ~1449) | invoke | grep |

Not found anywhere in `src/` and `src-tauri/src` (grep on 2026-12-08, plus an
earlier full read of `live_meeting.rs`): speech-rate or silence metrics, nudges.
`docs/Desktop/CALLMD_ARCHITECTURE_COMPARISON.md` lists them as plans (steps S3, S4).
Talk time by channel is the one part of S3 that exists (row above); it reads
segment timestamps only and produces no score.
