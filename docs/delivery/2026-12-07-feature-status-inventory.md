---
version: "0.1.0b"
created_at: "2026-12-07,Claude"
last_update: "2026-12-07,Claude"
status: "candidate"
superseded_by: null
attributes:
  domain: "delivery"
  doc_type: "status-inventory"
  scope: "Feature-by-feature status of FUNG derived from code, compared with the status documents"
  language: "English"
---

# FUNG feature status inventory (2026-12-07)

Method: three read-only agent passes over `main` at `20e29ac` (desktop code, mobile/web/Supabase
code, documentation audit). The lead spot-checked four claims (listed at the end). Nothing was
built, run or tested for this inventory. **WIRED means the UI, a registered command and a
non-stub implementation are connected. It does not mean it works on an installed machine.**
Agents report which files they read fully and which they only skimmed; skimmed areas are marked.
This is an agent inventory, not owner or human acceptance.

**Headline.** Most features are wired in source with tests. None has installed-build acceptance
for the v0.1.2 candidate (E5 has no passing report). Several features are default-off, need an
add-on the installer does not ship, or are backend-only.

## 1. Wired in source, in the default build

| Feature | Notes |
| --- | --- |
| Live capture: mic and loopback system audio | Windows loopback via WASAPI. Tests: `live_meeting` (46 Rust), `liveCaptureRouting`, `callmdLiveWorkspace` |
| Live transcript | Segments appear while recording; degrades to post-meeting if the worker dies. Uses bundled Whisper turbo. Not accepted on an installed build for v0.1.2 |
| Batch transcription and job engine | Import audio/video; kinds `summary.generate`, `transcript.retry`, `graph.build`, `speakers.diarize`, `export.render`; cancel; resume after relaunch |
| Per-endpoint routed capture (N apps to N endpoints plus mic) | Windows only. The in-app status text itself says source-aware export, recovery and enrichment acceptance remain open. E5 not passed (B-08) |
| Per-application PID capture | Experimental by decision 2026-11-07. Issue #96 open |
| Review and playback | Native PCM playback, per-source for routed recordings |
| Export | txt, json, srt, vtt and source audio, as queued jobs |
| Crash recovery | Launch notice; interrupted jobs re-queued |
| Transcript correction, speaker rename | Rename reuses a mobile command |
| Meeting tasks: propose, confirm, edit, CSV and Minute-of-Note export | Needs the local owner vault unlocked |
| Knowledge base (PDF import, metrics) | Windows-only parser |
| Product MCP server, local API, LAN toggle | Started from Settings. MCP `capture.control` lists sources only; no start-capture tool (MCP-04 not built) |
| Filesystem backup | UI copy says development/test only |
| Login, device pairing, FUNGWIRE server | Needs Supabase env; FUNGWIRE is off until the user enables it |

## 2. Works only with something the installer does not provide

| Feature | Needs |
| --- | --- |
| Summary, Q&A, meeting agent drafting | A user-installed Ollama at `127.0.0.1:11434`; nothing bundles or checks it |
| Diarization | In-app add-on (about 240 MB), Hugging Face token, gated pyannote model. Never run with a real token or recording |
| URL import | yt-dlp (not bundled); explicit consent toggle, default off |
| Zoom import | `FUNG_ZOOM_CLIENT_ID` at runtime |
| Whisper medium | Env var `FUNG_WHISPER_MODEL_PROFILE=medium`; no UI picker |

## 3. Present in code but off by default

- Dispatch to Zuri, Trello, Notion: needs a build flag (`VITE_FUNG_TASK_DISPATCH`) and runtime
  flags (`FUNG_TASK_DISPATCH`, plus a per-tracker flag).
- External meeting tools (MCP connectors): `VITE_FUNG_EXTERNAL_MEETING_TOOLS` and
  `FUNG_EXTERNAL_MEETING_TOOLS`.
- Voice identity: `FUNG_VOICE_IDENTITY=1`, Windows only. About 3.3k lines and 36 Rust tests, but
  no desktop UI (7 commands have no frontend caller), the enrol job always fails
  `MODEL_NOT_SELECTED`, and `speaker_embedding.py` is not bundled.

## 4. Partial

- Model lanes: only Whisper turbo (default) and medium are production lanes. `small` is
  rejected at runtime. The Qwen and transformers runtimes are not in the installer, so the
  "detailed transcription" button works only on a machine staged by hand.
- Meeting agent: cannot deliver anywhere. Delivery scope is hard-coded `local_preview_only`
  and the adapter is unconfigured.
- Cloud STT: reachable only from the FUNGWIRE server (phone delegation). Desktop import and
  live capture never use it, so the tier-policy toggle gates less than it implies.
- Project-wide ask (`meeting_ask`) and graph build wrapper: registered, no UI caller found.
- Mobile: see section 6.

## 5. Absent

- Auto-update (no updater plugin in `Cargo.toml` or `tauri.conf.json`).
- Cloud backup, Google Drive (cancelled 2026-09-17; legacy tables remain in migrations).
- On-device transcription on mobile (only a device-tier probe).
- Distributed Android build: APK CTAs disabled; `src-tauri/gen/android` and `.toolchains` are
  not on this machine, so the build script cannot run here.
- Release signing (installers unsigned).

## 6. Mobile, web and backend

| Feature | State |
| --- | --- |
| Mobile recording and live waveform | Wired; not verified on a device in this review |
| Mobile transcription via paired desktop | Wired for send, poll and write. No mobile screen reads `transcript_segments`, so the result is never shown |
| Timeline and Creative Studio | Partial and mock data: hard-coded sample turns and story state; some buttons do nothing (note filter chips, Sparkles, play timers) |
| Notes, graph, pairing, Google login | Wired |
| Mobile MCP toggle | Partial: access token is generated but never shown or used by the UI |
| Web `/app` | Wired (IndexedDB recorder, desktop connect link, paired devices). Loopback-only; cross-origin behaviour from the hosted page is unverified |
| Landing page | Windows download wired (now shows the published release, PR #184). Decorative waveform and graph |
| Edge function `device-enrollment` | Wired; only function directory present |

Tests: `test:mobile` runs `captureOrchestration` only. No tests found for TimelineScreen,
CreativeStudio, Dashboard or Landing.

## 7. Documentation gaps and contradictions

Gaps:
- `08-real-progress.md` (0.3.57b, last update 2026-12-03) lacks MCP-03/05, fung-cli, text/JSON
  export, voice-identity P3a, the revoke fix, and later specs. `Desktop/ARCHITECTURE.md`
  (2026-10-27) predates meeting tasks, voice identity, MCP-03/05 and delete/retention.
  `Mobile/IMPLEMENTATION_STATUS.md` (2026-09-24) trails seven later mobile commits.
- No status row in status docs for: Zoom ingestion, delete/rename/retention spec, context-pack
  spec, local-copilot addendum, speaker-identification spec.
- UI present in code but absent from the interface inventory and 08: Meeting Tasks, Meeting
  People, Diarization setup, Product MCP settings, Meeting Intelligence panel.
- `specs/README.md` omits eight specs and still lists the Google Drive specs without the
  cancellation.
- FR-124..129 and NFR-111 (delete/retention spec) are not in the requirements registry.

Contradictions (quoted by the audit; no ruling made here):
1. MCP-02 and MCP-03 status differs between `08-real-progress.md` (lines 402, 1953),
   `specs/README.md` line 35 and BACKLOG B-47.
2. Voice identity P3a (#156) is listed as in review in 08 and B-43, but git shows it merged.
3. `releases/v0.1.2.md` still says both PID and endpoint modes must pass, superseded by the
   2026-11-07 decision; 08 still says both installed gates remain open (B-12 not done).
4. `releases/README.md` omits v0.1.1, which exists as a git tag.
5. 08 "Not Implemented" says a full local API is absent, while its own changelog lists a
   recordings API and fung-cli read commands exist.
6. Registry front matter (2026-08-23) is older than its content (2026-11-29).

## 8. Lead spot-checks (done by reading the code or config)

- `127.0.0.1:11434` is the LLM endpoint in `cloud_executor.rs` (Ollama dependency).
- No updater entry in `Cargo.toml` or `tauri.conf.json`.
- Bundle resources list `.venv-whisper` (the Qwen and transformers runtimes are not listed
  in the lines checked).
- `meeting_ask` has no `.tsx` caller.

Everything else is the agents' report and was not re-verified.

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0b | 2026-12-07 | candidate | First code-derived feature status inventory with doc gap list | working-tree | Claude |
