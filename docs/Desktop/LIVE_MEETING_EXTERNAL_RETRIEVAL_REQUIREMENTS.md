---
version: "0.3.4b"
created_at: "2026-08-11T10:37:54+07:00,Agent: ATHER"
last_update: "2026-12-08,Agent: Claude"
status: "candidate"
superseded_by: null
attributes:
  domain: "meeting-intelligence"
  scope: "FUNG Desktop Live Meeting and controlled external retrieval"
  doc_type: "product-requirements"
---

# Live Meeting and Controlled External Retrieval Requirements

## Executive Summary

FUNG Desktop already routes real-time microphone/system capture, live transcript, current-topic extraction, local Knowledge Base questions, and post-meeting summaries. This document defines the missing product contract for a safe meeting assistant that may suggest and, only after an explicit preview and approval, execute a read-only external MCP lookup such as finding a document or reading a customer status from CRM.

The first delivery remains local-first. Capture and durable transcript work must continue when the local LLM, connector, network, MCP server, or external provider fails.

## Candidate extension boundary — 2026-09-21

The user requested live transcription and an Agent that joins Google Meet, retrieves knowledge and responds in the meeting. These are separate proposed capabilities, detailed in the [domain map](../architecture/MEETING_INTELLIGENCE_DOMAINS.md), [live spec](../specs/2026-09-21-live-meeting-transcription-spec.md), [knowledge spec](../specs/2026-09-21-meeting-knowledge-evidence-spec.md), [Agent spec](../specs/2026-09-21-meeting-agent-participation-spec.md) and [API decision](../decisions/2026-09-21-google-meet-agent-api-strategy.md).

**FR-101–116 and the read-only/non-autonomous scope below remain the contract for this legacy MCP retrieval lane.** In particular FR-108 per-call approval and BR-103 write denial are not removed. Meeting media/join/chat publication use a new separately approved adapter/policy boundary, not new tool names smuggled through the old allowlist.

| Concern | Legacy lane | Proposed extension |
| --- | --- | --- |
| Transcript | existing channel-labelled chunk results | LT revisions/cursors/API participants and qualified latency |
| Retrieval | manual scoped question + approved read-only MCP metadata/status | KE selected documents/content and citation bundles; separate content capability |
| Trigger | suggest/manual; transcript never authorizes tool execution | private context suggestions; bounded session policy required for public auto-response |
| Output | local sanitized result panel | MA same-Meet chat/link via explicit publication gate/outbox |
| Approval | exact per-call preview | old rule unchanged; new local knowledge/session-publication policy has its own scope |
| Completion proof | current legacy tests and real-connector gaps | new LT/KE/MA/GM acceptance, real Meet and deployment gates |

Current recording-scoped QA must not silently expand to historical/all-corpus search. Meeting participants' display names do not authorize knowledge access. The extension does not reopen canceled Google Drive backup work or make the local API internet-facing.

## Scope and Boundaries

### In Scope

- One supported entry point from P1 Meeting Mode into the real Live Meeting panel.
- Microphone plus optional system-audio capture with source-channel labels.
- Best-effort live topic, open-point, and action-item state.
- Manual local Knowledge Base question answering with cited evidence.
- Evidence-linked external lookup suggestions.
- Per-call preview and approval for read-only MCP tools.
- Generic MCP connector catalogue supporting document lookup and CRM status lookup capabilities.
- Sanitized result panel with origin, time, policy, query scope, and evidence context.
- Local audit/provenance without secret or raw full-transcript leakage.
- Existing post-meeting overview, key points, action items, and Markdown export.

### Out of Scope

- Autonomous execution triggered directly from transcript keywords.
- CRM create/update/delete, email sending, calendar changes, webhooks, or any external write.
- Sending a whole transcript or raw audio to an external connector.
- Vendor-specific HubSpot, Salesforce, Notion, Google Drive, or SharePoint integrations in the first slice.
- Screen capture, calendar auto-record, coaching scores, personality labels, or biometric identity.
- Replacing Tauri/Rust, GenesisBlockDB, the local control plane, or the BYOM provider boundary.

## Stakeholders and Personas

| Persona | Need | Protection |
|---|---|---|
| Meeting operator | Obtain relevant evidence without stopping the meeting | Clear preview, fast denial, capture never blocked |
| Project owner | Control which data and tools a meeting may use | Project/meeting-scoped, expiring, revocable grant |
| Participant/data subject | Avoid undisclosed recording or data disclosure | Consent state, minimization, visible external-call state |
| Administrator | Register approved connectors and inspect failures | Allowlist, keyring credentials, diagnostics, audit |
| Auditor | Reconstruct why a result appeared | Tool, connector, input refs, policy decision, output hash, timestamps |

## Use Cases

### UC-01 — Continue a local live meeting

The operator starts P1 Meeting Mode, optionally enables system audio, sees source-aware transcript segments, and receives topic updates. Local capture remains durable if intelligence services fail.

### UC-02 — Find a document mentioned in the meeting

FUNG detects or the user enters a question such as “เอกสารตัวนี้อยู่ไหน”. FUNG shows a suggestion containing the selected evidence span, connector, tool, fields leaving the device, and a read-only approval button. After approval, the result panel shows sanitized document metadata and its origin.

### UC-03 — Read customer status from CRM

The operator asks for a customer status. FUNG previews the customer identifier and the minimum CRM fields requested. After approval, a read-only tool returns status and provenance. FUNG does not update the CRM.

### UC-04 — Deny or revoke external access

The operator denies a suggestion or revokes the meeting grant. No request leaves the machine, the denial is audited, and local capture/transcript/summary continue.

### UC-05 — Finish the meeting offline

When the network or connector is unavailable, FUNG explains the failure without hiding local evidence. Stopping the meeting still runs the local summary/export path when its local model is available.

## Functional Requirements

| ID | Requirement | Priority | Current evidence/status |
|---|---|---|---|
| FR-101 | P1 `Start recording` and the fixed microphone control shall open the same real `LiveMeetingPanel`. | Must | Both entry points route to `LiveMeetingPanel`; `npm run test:desktop-bootstrap` passes 5/5, including the microphone-rail regression. |
| FR-102 | Live Meeting shall capture microphone and optional system audio as source channels, not verified identities. | Must | `live_meeting.rs` implements the source-channel boundary and its annotation now covers source intent; two-channel/real-device UAT remains required. |
| FR-103 | The UI shall render bounded live transcript segments with timestamp, channel/speaker label, and degradation state. | Must | Implemented and capped at 200 UI segments; the Live Meeting source annotation is green, while visual/device UAT remains required. |
| FR-104 | Topic intelligence shall expose topic, open points, action candidates, model origin, and unavailable/degraded state without blocking capture. | Must | Topic path is implemented and annotated; explicit unavailable-state and local-model/real-device verification remain incomplete. |
| FR-105 | Local questions shall search stored transcript and knowledge graph, return cited sources, and state when the search ceiling may truncate results. | Must | Implemented in `meeting_ask` and annotated; cited-result integration and restart review evidence remain incomplete. |
| FR-106 | FUNG may create an external-tool suggestion from a manual question or evidence span, but shall never execute from transcript text alone. | Must | Code-level default-off suggestion/preview surface implemented with focused fixture and frontend evidence; visual/keyboard UAT remains open. |
| FR-107 | Before an external call, FUNG shall show connector, tool, capability, selected evidence/input, fields leaving the machine, expected result type, expiry, and allow/deny controls. | Must | Code-level default-off preview, canonical hash, minimization, allow/deny, and execution recheck implemented; visual/keyboard and real-connector UAT remain open. |
| FR-108 | Every credentialed read/network egress shall require explicit per-call approval in the first release. | Must | Code-level default-deny one-time approval and revoke policy implemented with focused tests; real-connector and device UAT remain open. |
| FR-109 | Connector registration shall use an allowlisted generic MCP transport and expose only approved read-only capabilities. | Must | Allowlisted local stdio registration/execution and read-only capability filtering implemented behind default-off flags; Streamable HTTP and real-connector UAT remain open. |
| FR-110 | The Live Meeting result surface shall sanitize untrusted output and display connector/tool origin, request time, completion time, policy decision, evidence refs, and failure state. | Must | Sanitized, inert result/provenance surface and bounded backend result path implemented behind default-off flags; visual/keyboard and real-connector UAT remain open. |
| FR-111 | Every suggestion, approval, denial, revocation, execution, result, timeout, and failure shall append a local audit event without credentials or full raw transcript. | Must | Code-level external tool run/result/audit lifecycle implemented with focused integration evidence; artifact-wide secret scan remains open. |
| FR-112 | A project/meeting grant shall be capability-specific, expiring, revocable, and default-deny. | Must | Code-level capability-specific expiry/revoke/default-deny grant path implemented with focused policy/integration evidence; real-connector and device UAT remain open. |
| FR-113 | Credential material shall remain in OS keyring; GenesisBlockDB stores only credential references and non-secret connector metadata. | Must | Code-level transient registration-to-keyring and non-secret reference lifecycle implemented with focused tests; artifact-wide secret scan remains open. |
| FR-114 | External connector failure shall not pause, stop, or corrupt capture, transcript persistence, local search, or post-meeting jobs. | Must | Code-level bounded child-process failure isolation and active-recording-row integration evidence exists; restart, real-device capture-isolation, and real-connector gates remain open. |
| FR-115 | Stopping a meeting shall retain/generate overview, key points, action items, evidence refs, provider provenance, and reviewed Markdown export. | Must | Summary/export path is implemented and annotated; the relaunch smoke retained base transcript rows, but this run had no summary rows, so post-meeting review after restart remains open. |
| FR-116 | Settings shall expose connector health, granted read capabilities, credential-reference state, last diagnostic, and revoke/disconnect. | Should | Code-level default-off settings lifecycle exposes list/register/disconnect/revoke, granted capabilities, and credential-reference state; detailed health diagnostics and real UAT remain open. |
| FR-118 | A person shall review each AI-proposed meeting action item and confirm it as a task (with edits), reject it, or add a task the AI did not propose; reviewed proposals shall not reappear after extraction runs again, and the step uses no network. | Must | `meeting_tasks.rs` (Genesis schema v18 `meeting_tasks`), six Tauri commands and `MeetingTasksPanel` in Review › สรุปและถาม › งาน; Rust unit/integration tests and `npm run test:meeting-tasks`. Visual/keyboard UAT on an installed build remains open. Spec: `docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md` §4. |
| FR-119 | A confirmed task shall carry an assignee chosen from names in the project or typed freely, an optional due date and a priority; edits shall be revisioned and audited, and a stale edit shall be refused. | Must | Same implementation as FR-118; revision guard and audit events covered by Rust tests. Installed-build UAT remains open. |
| FR-120 | A person shall export a recording's confirmed tasks to a file they choose: a CSV that Excel opens with correct Thai text, or a Minute of Note `.md` with the meeting header, AI recap, decisions and the confirmed-task table. Unreviewed AI proposals and cancelled tasks shall not appear in either file, and export uses no network. | Must | `task_export.rs` (render, native save dialog, `export_artifacts` row and hash-only audit), `export_meeting_tasks` command, export buttons in `MeetingTasksPanel`; Rust tests and `npm run test:task-export`. Opening the CSV in Excel on an installed build remains open. |
| FR-121 | FUNG shall send confirmed tasks to Zuri Mission Control through Zuri's `meeting-action-intake.v1` API. The person first sees a local preview of every field that leaves the machine, then a Zuri dry-run, and the commit is sent only after their confirmation. The request goes only to the registered https host. | Must | `task_dispatch.rs` (`HttpsTransport`, dry-run/commit), schema v19, `TaskDispatchSection`, behind `FUNG_TASK_DISPATCH=1` + `VITE_FUNG_TASK_DISPATCH=1`; Rust tests with a fake Zuri and `npm run test:task-dispatch`. No real-Zuri or installed-build UAT yet. |
| FR-122 | FUNG shall send confirmed tasks to Trello (one card per task) and Notion (one database page per task) through each system's create API, after a local preview of every field and one approval of at most 20 tasks. Requests go only to `api.trello.com` / `api.notion.com` and their fixed endpoints; credentials stay in the OS keyring. A send whose outcome is unknown is not repeated until the person checks the destination and asks again. | Must | `task_trackers.rs` (`HttpsTrackerTransport`, endpoint allowlist, options/preview/send), `TrackerDispatchSection`, behind `FUNG_TASK_DISPATCH=1` plus `FUNG_TASK_DISPATCH_TRELLO=1` / `FUNG_TASK_DISPATCH_NOTION=1`; Rust tests with a fake tracker and `npm run test:task-trackers`. No real-account or installed-build UAT yet. Jira is not built. |
| FR-123 | Each task shall show its send state (checked, sent, failed with reason). Sending the same tasks again shall not create duplicates in the destination. | Must | `meeting_task_dispatches` rows, `trace.idempotencyKey` derived from task revisions, Zuri `replay` handling; Rust tests cover timeout-then-replay and stale previews. Real-Zuri UAT open. |
| FR-124 | A person shall see, for a recording's stored segments, how much time each capture channel (microphone, system audio) has speech, each channel's share, its longest unbroken stretch and the number of overlaps, computed only from segment timestamps and labelled by capture channel with the formula version and the evidence behind it. The card shows no data rather than an even split, and is not shown as the whole recording while any segment's channel is unknown. | Should | `src/lib/liveTalkMetrics.ts`, card in `LiveWorkspace.tsx`, `capture_channel_for_speaker_key` and `transcript_view` `captureChannel`; spec `docs/specs/2026-12-08-live-talk-metrics-spec.md`. Unit tests run; not seen in an installed build. |
| FR-125 | The same card shall also show each channel's speech rate in text characters per minute of its talk time and the time without transcribed speech between the first and last segment (total, longest gap, share), with no score and no clamping. | Should | `src/lib/liveTalkMetrics.ts` (`talk-metrics/2`), rows in the same card; unit tests run, not seen in an installed build. Built before approval: awaits owner approval and question Q1 of the spec (characters or syllables). |

## Non-Functional Requirements

| ID | Requirement | Verification target |
|---|---|---|
| NFR-101 | Local-first availability | Capture and transcript durability pass with network disabled and connector process killed. |
| NFR-102 | Data minimization | External payload contains only approved fields and selected refs; no audio/full transcript in negative tests. |
| NFR-103 | Security | Secrets never appear in Genesis rows, logs, events, serialized UI state, crash reports, or test snapshots. |
| NFR-104 | Responsiveness | Suggest/preview work never runs on the UI or capture thread; UI feedback begins within 250 ms. |
| NFR-105 | Bounded execution | Default read timeout is 15 seconds, output is capped at 256 KiB, and cancellation is supported. |
| NFR-106 | Accessibility | All approval/result states are keyboard-operable, visibly focused, text-labelled, and not color-only; Thai retains readable line height. |
| NFR-107 | Auditability | Every completed or denied call resolves to one immutable audit chain and stable output hash. |
| NFR-108 | Untrusted rendering | Markdown/links are sanitized; scripts, HTML execution, file URLs, and automatic navigation are rejected. |
| NFR-109 | Compatibility | Initial Desktop target is Windows/Tauri v2; local capture remains functional without any connector installed. |
| NFR-110 | Testability | Policy, minimization, denial, revoke, timeout, sanitization, and capture-isolation paths have automated tests plus one real-connector UAT. |

## Business Rules

| ID | Rule |
|---|---|
| BR-101 | External access is default-deny and opt-in per meeting/project. |
| BR-102 | Transcript keywords may suggest but cannot authorize or execute a tool. |
| BR-103 | First release exposes read-only tools; every write capability is rejected even if advertised by the server. |
| BR-104 | A grant cannot outlive the meeting unless the user explicitly creates a separate project grant in Settings. |
| BR-105 | Denial, cancellation, timeout, or connector failure cannot degrade durable local capture. |
| BR-106 | External results are evidence with provenance, not verified truth; the UI must state source and retrieval time. |
| BR-107 | Credentials are never stored in project export, Genesis payloads, logs, or the MCP result artifact. |
| BR-108 | Full transcript/audio export to an external service requires a future separately approved egress design. |
| BR-109 | Talk metrics are counts and durations with a named formula version and visible evidence. FUNG shows no hidden or composite score, no ideal band and no judgement of a person; a capture channel is never presented as a named speaker. |

## Acceptance Criteria

| ID | Acceptance criterion |
|---|---|
| AC-101 | Both supported recording entry points open the same Live Meeting panel and no mock recording state is shown as real. |
| AC-102 | A 30-minute two-channel fixture produces durable chunks and live segments while a killed topic model leaves capture running. |
| AC-103 | “เอกสารตัวนี้อยู่ไหน” can return a cited local result without network access. |
| AC-104 | A document MCP lookup shows a preview and sends zero bytes before approval. |
| AC-105 | A CRM status lookup sends only the approved customer key/fields and renders a sanitized, sourced result. |
| AC-106 | Deny/revoke/expired grant paths issue no external call and append an audit event. |
| AC-107 | Any advertised write tool is filtered and cannot be approved or executed. |
| AC-108 | Killing or timing out the MCP server leaves capture, transcript, stop, summary retry, and export controls operational. |
| AC-109 | Secret-leak scans find no connector secret in GenesisBlockDB, logs, UI snapshots, exports, or error strings. |
| AC-110 | Result HTML/script/file URLs are neutralized and cannot execute or navigate automatically. |
| AC-111 | Post-meeting overview, key points, actions, evidence refs, model provenance, and Markdown artifact remain reviewable after restart. |
| AC-112 | Keyboard-only UAT can preview, approve, deny, revoke, inspect sources, and dismiss results at 1200 × 780. |
| AC-113 | In an installed build the talk-metrics card shows the same numbers as a hand calculation from the transcript beside it, shows no data for an empty recording, and is hidden while any segment's channel is unknown. Not yet run. |

## Requirement Traceability Baseline

| Requirement group | Design owner | Existing implementation | Planned implementation/tests |
|---|---|---|---|
| FR-101–FR-105 | `07-meeting-mode.md`, current Live Meeting code | `App.tsx`, `LiveMeetingPanel.tsx`, `live_meeting.rs`, `meeting_intel.rs`; FR-102–FR-105 carry implementation-file annotations, while FR-101 is anchored by the desktop-bootstrap test annotation. | Entry repair, degradation UI, and focused runtime tests exist; two-channel, local-model, visual, device, and cited-result UAT remain open. |
| FR-106–FR-114 | External retrieval security design | Current working tree: default-off eight-command Rust boundary, allowlisted stdio adapter, policy/grant/keyring/audit/sanitizer path, Genesis entities, and embedded `ExternalMeetingToolsPanel`; the annotation contract covers all 26 FR/NFR IDs across implementation and test intent. | Focused fixture/unit/integration/frontend evidence exists; artifact-secret-scan, visual/keyboard, restart, real-device capture-isolation, and real-connector gates remain open. |
| FR-115 | Architecture + current meeting intelligence | `meeting_intel.rs` plus `LiveMeetingPanel.tsx` | Base rows survive relaunch; summary/export review after restart remains open because the UAT dataset has no persisted summary row. |
| FR-116 | External retrieval security design | Current working tree: default-off operator list/register/disconnect/revoke lifecycle with non-secret connector summaries and credential-reference state. | Detailed health diagnostics, visual/keyboard, real-connector, and device UAT remain open. |
| FR-118–FR-119 | `docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md` §4 | `meeting_tasks.rs`, `genesis_adapter.rs` schema v18, `lib.rs` commands, `src/lib/meetingTasks.ts`, `MeetingTasksPanel.tsx` | Rust module tests and `tests/meetingTasks.test.mjs` exist; installed-build visual/keyboard UAT remains open. |
| FR-120 | spec §5 | `task_export.rs`, `lib.rs` `export_meeting_tasks`, `src/lib/taskExport.ts`, `MeetingTasksPanel.tsx` | Rust module tests and `tests/taskExport.test.mjs` exist; Excel check on an installed build remains open. |
| FR-122, FR-123 | spec §6.1, §7.2a, §9; egress register §1.12 | `task_trackers.rs`, `task_dispatch.rs` (per-kind status), `lib.rs` tracker commands, `src/lib/taskTrackers.ts`, `TrackerDispatchSection.tsx` | Rust module tests and `tests/taskTrackers.test.mjs` exist; UAT with real Trello and Notion accounts remains open. |
| FR-124, FR-125 | `docs/specs/2026-12-08-live-talk-metrics-spec.md` §4 | FR-124, FR-125: `src/lib/liveTalkMetrics.ts`, `LiveWorkspace.tsx`, `live_meeting.rs` `capture_channel_for_speaker_key`, `lib.rs` `transcript_view` | `tests/liveTalkMetrics.test.mjs` and Rust tests exist; AC-113 installed-build check remains open. |
| FR-121, FR-123 | spec §6.2, §7, §9; egress register §1.11 | `task_dispatch.rs`, `genesis_adapter.rs` schema v19, `lib.rs` commands, `src/lib/taskDispatch.ts`, `TaskDispatchSection.tsx` | Rust module tests and `tests/taskDispatch.test.mjs` exist; UAT against a real Zuri over HTTPS remains open. |

## Version Diff

| Version | Change |
|---|---|
| 0.3.4b | Added FR-124 (talk time by capture channel, built), FR-125 (speech rate and silence, proposed), BR-109 and AC-113 for slice S3. |
| 0.3.3b | Added FR-122 for sending confirmed tasks to Trello and Notion (P4). |
| 0.3.2b | Added FR-120 for exporting confirmed tasks to `.csv` and a Minute of Note `.md` (P2). |
| 0.3.1b | Added FR-121 and FR-123 for sending confirmed tasks to Zuri (P3). |
| 0.3.0b | Added FR-118 and FR-119 for local review, confirmation and assignment of AI-proposed meeting tasks (P1 of the meeting task dispatch spec). |
| 0.2.0b | Linked candidate live/knowledge/Google Meet participation requirements while preserving the existing read-only per-call MCP contract. |
| 0.1.3b | Expanded executable source/test-intent annotations to all 26 FR/NFR IDs, recorded the 195/195 Rust regression, and added bounded restart/UAT evidence without closing blocked visual, device, or real-connector gates. |
| 0.1.2b | Corrected FR-101 to record that both recording entry points route to `LiveMeetingPanel`, backed by the passing desktop-bootstrap microphone-rail regression; all other UAT and open-gate boundaries are unchanged. |
| 0.1.1b | Truth-synced FR-106--FR-114 and FR-116 plus their mapping rows to the current default-off code-level operator/backend evidence, while retaining every real-connector, visual/keyboard, restart, artifact-secret-scan, device, and full-regression gate. |
| 0.1.0b | Established traceable product, security, accessibility, and verification requirements for controlled read-only meeting retrieval. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
|---|---|---|---|---|---|
| 0.3.4b | 2026-12-08 | candidate | Added FR-124, FR-125, BR-109, AC-113 for talk metrics (S3); owner approval pending. | pending | Claude |
| 0.3.3b | 2026-11-29 | candidate | Added FR-122 (Trello and Notion dispatch) with code-level evidence; real-account UAT open. | pending | Claude |
| 0.3.2b | 2026-11-29 | candidate | Added FR-120 (task file export) with code-level evidence; Excel check on an installed build open. | pending | Claude |
| 0.3.1b | 2026-11-29 | candidate | Added FR-121 and FR-123 (Zuri dispatch) with code-level evidence; real-Zuri UAT open. | pending | Claude |
| 0.3.0b | 2026-11-29 | candidate | Added FR-118 and FR-119 (meeting task review and assignment) with code-level evidence; installed-build UAT open. | pending | Claude |
| 0.2.0b | 2026-09-21 | candidate | Linked candidate live/knowledge/Google Meet participation requirements while preserving the existing read-only per-call MCP contract. | working-tree | RWANG |
| 0.1.4b | 2026-08-12 | candidate | Clarified that FR-101 is test-anchored while the combined implementation/test annotation contract covers all 26 IDs. | pending | ATHER |
| 0.1.3b | 2026-08-12 | candidate | Expanded all-26 annotation intent, recorded full Rust regression and bounded restart evidence; retained blocked visual/device/real-connector gates. | pending | ATHER |
| 0.1.2b | 2026-08-12 | candidate | Corrected FR-101 entry-point routing evidence; retained all UAT and release gates. | pending | ATHER |
| 0.1.1b | 2026-08-12 | candidate | Truth-synced current implementation evidence without closing UAT or release gates. | pending | ATHER |
| 0.1.0b | 2026-08-11 | candidate | Added FR/NFR/BR/AC baseline for Live Meeting and controlled external retrieval. | pending | ATHER |
