// @req FR-103
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  RUNNABLE_JOB_TYPES,
  isJobActionEnabled,
  jobActionBlockedReason,
  routedTranscriptionBlockReason,
  resolveJobAction,
} from "../src/lib/jobActions.ts";
globalThis.window = {};
const { beginTranscriptLoad, settleTranscriptLoad, createJob } = await import("../src/tauri.ts");

/**
 * The whole point of this module is that a button either does something or
 * says why it cannot. These tests pin both halves, and the last one pins the
 * runnable set against the Rust enum so the two cannot drift into a UI that
 * offers work the engine will refuse.
 */

test("the summary buttons all queue the one pass that produces them", () => {
  // Recap, intent, and actions are three views of a single summarisation
  // run. Queueing three jobs would run the same LLM pass three times.
  for (const value of ["summary.recap", "summary.intent", "summary.actions"]) {
    assert.deepEqual(resolveJobAction(value), {
      kind: "queue",
      jobType: "summary.generate",
      needsRecording: true,
    });
  }
});

test("transcribe is the import flow, not a queued job", () => {
  assert.deepEqual(resolveJobAction("transcript.transcribe"), {
    kind: "import",
  });
});

test("the transcript catch-up pass and the graph build queue as themselves", () => {
  assert.equal(resolveJobAction("transcript.retry").jobType, "transcript.retry");
  assert.equal(resolveJobAction("transcript.detailed").jobType, "transcript.detailed");
  assert.equal(resolveJobAction("graph.build").jobType, "graph.build");
});

test("every button with no implementation says which one it is", () => {
  // A generic "not available" would leave the user unable to tell a missing
  // model from a feature nobody wrote. Each reason must be distinct.
  const inert = [
    "capture.marker",
    "speakers.lock",
    "review.evidence",
    "summary.compare",
    "export.queue",
    "archive.project",
  ];
  const reasons = new Set();
  for (const value of inert) {
    const plan = resolveJobAction(value);
    assert.equal(plan.kind, "unavailable", `${value} must not be runnable`);
    assert.ok(plan.reason.length > 0, `${value} needs a reason`);
    reasons.add(plan.reason);
  }
  assert.equal(
    reasons.size,
    inert.length,
    "each unavailable action needs its own reason, not one shared blanket",
  );
});

test("an unknown job type is refused rather than passed through", () => {
  const plan = resolveJobAction("something.invented");
  assert.equal(plan.kind, "unavailable");
  assert.match(plan.reason, /something\.invented/);
});

test("an unimplemented action is disabled even when a recording exists", () => {
  assert.equal(isJobActionEnabled("archive.project", true), false);
  assert.equal(
    jobActionBlockedReason("archive.project", true),
    resolveJobAction("archive.project").reason,
  );
});

test("routed retry is available only for completed recordings while detailed and diarization stay blocked", () => {
  const reason = "การถอดความสำหรับการบันทึกแบบอุปกรณ์เฉพาะต่อแอปยังไม่พร้อม";
  for (const action of ["transcript.detailed", "speakers.diarize"]) {
    assert.equal(routedTranscriptionBlockReason(action, "routed_endpoint", "completed"), reason);
    assert.equal(routedTranscriptionBlockReason(action, "routed_endpoint", "partial"), reason);
    assert.equal(routedTranscriptionBlockReason(action, "routed_endpoint_pending", "completed"), reason);
  }
  assert.equal(routedTranscriptionBlockReason("transcript.retry", "routed_endpoint", "completed"), null);
  assert.equal(routedTranscriptionBlockReason("transcript.retry", "routed_endpoint", "partial"), reason);
  assert.equal(routedTranscriptionBlockReason("transcript.retry", "routed_endpoint_pending", "completed"), reason);
  for (const source of ["microphone", "system", "import", "file"]) {
    assert.equal(routedTranscriptionBlockReason("transcript.retry", source, "completed"), null);
    assert.equal(routedTranscriptionBlockReason("transcript.detailed", source, "completed"), null);
    assert.equal(routedTranscriptionBlockReason("speakers.diarize", source, "completed"), null);
  }
  assert.equal(routedTranscriptionBlockReason("export.render", "routed_endpoint"), null);

  const review = readFileSync("src/components/desktop/RecordingReview.tsx", "utf8");
  assert.match(review, /recordingSource=\{recording\.data\.source\}/);
  assert.match(review, /recordingStatus=\{recording\.data\.status\}/);
  const blockReasons = new Map([
    ["transcript.retry", "routedTranscriptionReason"],
    ["transcript.detailed", "detailedTranscriptionReason"],
    ["speakers.diarize", "diarizationBlockReason"],
  ]);
  for (const [action, blockReason] of blockReasons) {
    assert.match(review, new RegExp(`routedTranscriptionBlockReason\\(\\s*"${action}"`));
    const actionOffset = review.indexOf(`queue("${action}"`);
    const buttonStart = review.lastIndexOf("<button", actionOffset);
    const buttonEnd = review.indexOf("</button>", actionOffset);
    assert.ok(actionOffset >= 0 && buttonStart >= 0 && buttonEnd > actionOffset);
    const button = review.slice(buttonStart, buttonEnd);
    assert.match(button, new RegExp(`disabled=\\{[^}]*${blockReason} !== null`));
    assert.match(button, new RegExp(`title=\\{${blockReason}`));
  }
  assert.match(review, /routedTranscriptionReason[\s\S]*role="status"/);
  assert.match(review, /if \(routedBlockReason\)\s*\{\s*setNotice\(routedBlockReason\);\s*return;/);
});

test("routed transcript labels flow from speaker records to the review", () => {
  const live = readFileSync("src-tauri/src/live_meeting.rs", "utf8");
  const native = readFileSync("src-tauri/src/lib.rs", "utf8");
  const review = readFileSync("src/components/desktop/RecordingReview.tsx", "utf8");
  const speakerKey = live.slice(live.indexOf("fn routed_speaker_key"), live.indexOf("fn routed_worker_channel"));
  const publisher = live.slice(live.indexOf("impl RoutedTranscriptPublisher"), live.indexOf("/// Transcribes only completed"));
  assert.match(speakerKey, /"microphone"\s*=>\s*Ok\("me"\.into\(\)\)/);
  assert.match(speakerKey, /"endpoint"\s*=>\s*Ok\(format!\("route:\{\}", source\.id\)\)/);
  assert.match(publisher, /let display_name = if source\.kind == "microphone"/);
  assert.match(publisher, /"display_name": display_name/);
  assert.match(publisher, /"speaker_id": speaker_id/);
  assert.match(native, /speaker_names\.get\(id\)\.cloned\(\)/);
  assert.match(review, /segment\.speakerName\s*\?\?\s*segment\.speakerId/);
});

test("routed post-stop surfaces no longer claim transcription is not ready", () => {
  const oldNotice = "บันทึกเสียงแล้ว · การถอดความสำหรับโหมดนี้ยังไม่พร้อม";
  for (const file of ["src/App.tsx", "src/components/desktop/LiveWorkspace.tsx"]) {
    assert.ok(!readFileSync(file, "utf8").includes(oldNotice), file);
  }
});

test("a runnable action waits for a recording rather than queueing nothing", () => {
  assert.equal(isJobActionEnabled("summary.recap", false), false);
  assert.equal(isJobActionEnabled("summary.recap", true), true);
  // The two blocked states must read differently: one clears on its own.
  assert.notEqual(
    jobActionBlockedReason("summary.recap", false),
    jobActionBlockedReason("archive.project", false),
  );
  assert.equal(jobActionBlockedReason("summary.recap", true), null);
});

test("import stays available before any recording exists", () => {
  // It is how the first recording gets made; gating it on one would deadlock.
  assert.equal(isJobActionEnabled("transcript.transcribe", false), true);
});

test("the runnable set matches the job kinds the engine registers", () => {
  // The Rust enum is the authority. If a kind is added there and not here,
  // the UI silently keeps calling it unsupported.
  const rust = readFileSync("src-tauri/src/job_engine.rs", "utf8");
  const native = readFileSync("src-tauri/src/lib.rs", "utf8");
  const arm = /JobKind::\w+ => "([a-z.]+)"/g;
  const registered = new Set();
  for (const match of rust.matchAll(arm)) {
    registered.add(match[1]);
  }
  if (native.includes('kinds.push("transcript.detailed")')) {
    registered.add("transcript.detailed");
  }
  // Engine-only kinds are registered in JobKind but never offered to the UI:
  // voice.identity.enroll takes an `enrollment:<id>` subject instead of a
  // recording and is queued only by the native enrollment service
  // (JobKind::STORED, not JobKind::ALL). Adding a kind here is a deliberate
  // decision, not a way to silence drift.
  const engineOnly = ["voice.identity.enroll"];
  for (const kind of engineOnly) {
    assert.ok(registered.has(kind), `engine-only kind ${kind} is no longer registered`);
    assert.ok(!RUNNABLE_JOB_TYPES.includes(kind), `${kind} must not be UI-runnable`);
    registered.delete(kind);
  }
  assert.deepEqual(
    [...registered].sort(),
    [...RUNNABLE_JOB_TYPES].sort(),
    "job_engine::JobKind and RUNNABLE_JOB_TYPES have drifted apart",
  );
});

test("the active desktop shell routes work through surfaces instead of legacy tile rows", () => {
  const app = readFileSync("src/App.tsx", "utf8");
  const shell = readFileSync("src/components/desktop/DesktopShell.tsx", "utf8");
  assert.match(app, /<DesktopShell[\s\S]*showLive:/, "the app must delegate desktop work to the active shell");
  assert.match(app, /showReview: openReviewSurface/, "review must be an explicit active surface");
  assert.match(app, /showOutput: openOutputSurface/, "output must be an explicit active surface");
  assert.match(shell, /id: "live"/, "the shell must expose the live surface");
  assert.match(shell, /id: "review"/, "the shell must expose the review surface");
  assert.match(
    shell,
    /surface === "output"\s*\?\s*actions\.showOutput/,
    "storage navigation must route through the output surface action",
  );
  assert.match(app, /visible=\{activeSurface === "live"\}/, "live content must follow the active surface");
  assert.match(
    app,
    /visible=\{activeSurface === "review"\s*&&\s*!meetingIntelligenceOpen\}/,
    "review content must yield to the explicit Meeting Intelligence panel",
  );
  assert.match(app, /mainContent=\{activeSurface === "output" \?/, "output content must follow the active surface");
});

test("queued jobs target the recording selected in the review surface", () => {
  const review = readFileSync("src/components/desktop/RecordingReview.tsx", "utf8");
  // Selection is now owned by the review controller instead of App.tsx; queueing
  // must still validate that exact project/recording pair before dispatch.
  assert.match(
    review,
    /public async queueExistingJob\([\s\S]*if \(!sameKey\(selection, this\.currentSelection\)\)[\s\S]*this\.bridge\.createJob\(jobType, selection\.projectId, selection\.recordingId\)/,
  );
});

// @req D-MVP-01
test("transcript load state rejects stale completions and failed reads", () => {
  const viewA = {
    segments: [{ recordingId: "rec-a" }],
    capped: false,
    cap: 1000,
    cappedRecordingIds: [],
  };
  const viewB = {
    segments: [{ recordingId: "rec-b" }],
    capped: false,
    cap: 1000,
    cappedRecordingIds: [],
  };

  let state = beginTranscriptLoad("rec-a", 1);
  state = settleTranscriptLoad(state, {
    requestId: 1,
    recordingId: "rec-a",
    outcome: { status: "fulfilled", view: viewA },
  });
  assert.equal(state.status, "ready");
  assert.equal(state.view, viewA);

  state = beginTranscriptLoad("rec-b", 2);
  const stale = settleTranscriptLoad(state, {
    requestId: 1,
    recordingId: "rec-a",
    outcome: { status: "fulfilled", view: viewA },
  });
  assert.equal(stale.status, "loading");
  assert.equal(stale.view, null);

  const current = settleTranscriptLoad(state, {
    requestId: 2,
    recordingId: "rec-b",
    outcome: { status: "fulfilled", view: viewB },
  });
  assert.equal(current.status, "ready");
  assert.equal(current.recordingId, "rec-b");
  assert.equal(current.view, viewB);

  const rejected = settleTranscriptLoad(beginTranscriptLoad("rec-c", 3), {
    requestId: 3,
    recordingId: "rec-c",
    outcome: { status: "rejected" },
  });
  assert.equal(rejected.status, "rejected");
  assert.equal(rejected.view, null);
});

// @req D-MVP-01
test("an imported transcription success activates and finalizes its recording", () => {
  const lib = readFileSync("src-tauri/src/lib.rs", "utf8");
  const pipeline = lib.slice(lib.indexOf("fn run_import_pipeline"));
  const success = pipeline.slice(pipeline.indexOf("Ok(output)"), pipeline.indexOf("Err(message)", pipeline.indexOf("Ok(output)")));
  const finalizer = lib.slice(lib.indexOf("fn finalize_import_success"), lib.indexOf("fn run_import_pipeline"));

  assert.match(
    success,
    /finalize_import_success\(/,
    "successful import must run the atomic handoff finalizer",
  );
  assert.match(
    finalizer,
    /upsert\(\s*"projects"[\s\S]*active_recording_id[\s\S]*recording_id[\s\S]*\)/,
    "successful import must atomically select the imported recording",
  );
  assert.match(
    finalizer,
    /audio_chunks[\s\S]*end_ms[\s\S]*output\.duration_ms[\s\S]*transcribed_at/,
    "successful import must finalize the imported chunk and stamp transcription",
  );
});

test("transcript retrieval is recording-scoped through the desktop bridge", () => {
  const api = readFileSync("src/tauri.ts", "utf8");
  const lib = readFileSync("src-tauri/src/lib.rs", "utf8");
  const review = readFileSync("src/components/desktop/RecordingReview.tsx", "utf8");

  assert.match(
    api,
    /export async function listTranscriptSegments\(\s*projectId: string,\s*recordingId: string,\s*\)/,
    "the bridge must require the selected recording",
  );
  assert.match(
    lib,
    /fn list_transcript_segments\([\s\S]*project_id: String,[\s\S]*recording_id: String,/,
    "the Tauri command must require the selected recording",
  );
  assert.match(
    lib,
    /transcript_segments[\s\S]*recording_id[\s\S]*serde_json::json!\(recording_id\)/,
    "the backend query must filter by recording id",
  );
  assert.match(
    review,
    /this\.bridge\.listTranscriptSegments\([\s\S]*selection\.projectId,[\s\S]*selection\.recordingId,/,
    "the review controller must load only the selected recording transcript",
  );
});

test("an import rejection is shown as a terminal failure with a next step", () => {
  const app = readFileSync("src/App.tsx", "utf8");
  const importFlow = app.slice(
    app.indexOf("const handleImportAndTranscribe"),
    app.indexOf("const transcriptBlockedReason"),
  );
  assert.match(
    importFlow,
    /const job = await importAndTranscribe\([\s\S]*const finished = await pollJobUntilDone\(job\.id\)[\s\S]*catch \{[\s\S]*setActionNotice\("นำเข้าและถอดเสียงไม่สำเร็จ — ตรวจสอบไฟล์และ local model แล้วลองใหม่"\)/,
    "the import flow must surface rejected import or polling calls with an actionable notice",
  );
  assert.match(
    importFlow,
    /finished\?\.status === "failed"[\s\S]*setActionNotice\("นำเข้าและถอดเสียงไม่สำเร็จ — ตรวจสอบไฟล์และ local model แล้วลองใหม่"\)/,
    "a terminal failed job must use the same non-secret notice",
  );
  assert.doesNotMatch(importFlow, /finished\.errorMessage/, "the notice must not echo worker error details");
});

// @req D-MVP-02
test("manual transcript corrections stay recording-scoped and auditable", () => {
  const api = readFileSync("src/tauri.ts", "utf8");
  const lib = readFileSync("src-tauri/src/lib.rs", "utf8");
  const review = readFileSync("src/components/desktop/RecordingReview.tsx", "utf8");

  assert.match(
    api,
    /export async function correctTranscriptSegment\([\s\S]*projectId: string,[\s\S]*recordingId: string,[\s\S]*segmentId: string,[\s\S]*correctedText: string,/,
    "the bridge must require project, recording, segment, and corrected text",
  );
  assert.match(
    lib,
    /fn correct_transcript_segment\([\s\S]*project_id: String,[\s\S]*recording_id: String,[\s\S]*segment_id: String,[\s\S]*corrected_text: String,/,
    "the native command must receive the selected recording scope",
  );
  assert.match(
    lib,
    /transcript_refinement_proposals[\s\S]*manual_user_correction[\s\S]*status[\s\S]*accepted/,
    "a correction must retain its before/after proposal provenance",
  );
  assert.match(
    lib,
    /transcript\.segment\.corrected/,
    "a correction must leave a local audit event",
  );
  assert.match(
    review,
    /<textarea[\s\S]*value=\{draft\}[\s\S]*onChange=\{\(event\) => setDraft\(event\.target\.value\)\}/,
    "the review surface must expose an editable transcript control",
  );
  assert.match(
    review,
    /actions\.correctSegment\(selection, segment\.id, draft\)/,
    "the review surface must call the recording-scoped correction path",
  );
});

// @req D-MVP-05
test("export queue records source artifacts and transcodes supported imported formats locally", () => {
  const engine = readFileSync("src-tauri/src/job_engine.rs", "utf8");
  const audioExport = readFileSync("src-tauri/src/audio_export.rs", "utf8");
  const transcode = readFileSync("scripts/transcode_audio.py", "utf8");
  const tauriConfig = readFileSync("src-tauri/tauri.conf.json", "utf8");
  const review = readFileSync("src/components/desktop/RecordingReview.tsx", "utf8");

  assert.match(
    engine,
    /audio_export::render_source_audio_channels[\s\S]*map_err\([\s\S]*export_failed/,
    "the durable export job must fail honestly when any audio channel fails",
  );
  assert.doesNotMatch(engine, /ข้าม audio export/, "audio failure must not become subtitle-only success");
  assert.match(
    audioExport,
    /audio\/wav.*audio\/mpeg.*export_artifacts/s,
    "source WAV and MP3 exports must be persisted as typed artifacts",
  );
  assert.match(
    audioExport,
    /transcode_source[\s\S]*transcode_audio\.py/,
    "unsupported source formats must use the bundled local transcoder",
  );
  assert.match(
    transcode,
    /codec = "pcm_s16le"/,
    "the local worker must encode explicit WAV output",
  );
  assert.match(
    transcode,
    /libmp3lame/,
    "the local worker must encode explicit MP3 output",
  );
  assert.match(
    tauriConfig,
    /transcode_audio\.py/,
    "the transcoder must be included in packaged resources",
  );
  assert.match(
    review,
    /const artifacts = state\.data \?\? \[\][\s\S]*artifacts\.map\(\(artifact\) => \([\s\S]*\{artifact\.kind\.toUpperCase\(\)\}[\s\S]*exportArtifactFilename\(artifact\.filePath\)/,
    "the review surface must display the persisted artifact kinds, including audio exports",
  );
});

test("create_job carries useConfirmedNames only when it is explicitly requested", async () => {
  const calls = [];
  globalThis.window.__TAURI_INTERNALS__ = {
    invoke: async (command, args) => {
      calls.push({ command, args });
      return { id: "job-1", status: "queued" };
    },
  };
  try {
    await createJob("summary.generate", "p1", "r1", { useConfirmedNames: true });
    await createJob("export.render", "p1", "r1");
    await createJob("export.render", "p1", "r1", { useConfirmedNames: false });
  } finally {
    delete globalThis.window.__TAURI_INTERNALS__;
  }
  assert.deepEqual(calls.map(({ command, args }) => ({ command, args })), [
    { command: "create_job", args: { jobType: "summary.generate", projectId: "p1", recordingId: "r1", useConfirmedNames: true } },
    { command: "create_job", args: { jobType: "export.render", projectId: "p1", recordingId: "r1" } },
    { command: "create_job", args: { jobType: "export.render", projectId: "p1", recordingId: "r1" } },
  ]);
});

test("the review surface offers confirmed names only for export and summary", () => {
  // The checkbox wiring lives inside a React component the node runner cannot
  // render; the controller and bridge halves are covered behaviourally above
  // and in callmdRecordingReview.test.mjs.
  const review = readFileSync("src/components/desktop/RecordingReview.tsx", "utf8");
  assert.match(review, /ใช้ชื่อบุคคลที่ยืนยันแล้ว/);
  assert.match(review, /\(jobType === "export\.render" \|\| jobType === "summary\.generate"\) && confirmedNames/);
});

// @req D-MVP-02
test("a queued job names the running job it waits for (issue #131)", async () => {
  const { queuedJobWaitReason, JOB_TYPE_LABELS } = await import("../src/lib/jobActions.ts");
  const exportJob = { id: "e", type: "export.render", status: "queued" };
  const summary = { id: "s", type: "summary.generate", status: "running" };
  assert.equal(
    queuedJobWaitReason(exportJob, [exportJob, summary]),
    "ตอนนี้กำลังรอสรุปการประชุมให้เสร็จก่อน · FUNG ทำงานเบื้องหลังทีละงาน",
  );
  assert.equal(queuedJobWaitReason(exportJob, [exportJob]), null, "nothing running, nothing to explain");
  assert.equal(queuedJobWaitReason({ ...exportJob, status: "running" }, [summary]), null);
  // Rows outside the engine (the import flow's transcript.transcribe) never hold the worker.
  assert.equal(queuedJobWaitReason(exportJob, [exportJob, { id: "x", type: "transcript.transcribe", status: "running" }]), null);
  // Labels must match the Rust JobKind labels.
  const engine = readFileSync(new URL("../src-tauri/src/job_engine.rs", import.meta.url), "utf8");
  for (const label of Object.values(JOB_TYPE_LABELS)) {
    assert.ok(engine.includes(`"${label}"`), `job_engine.rs has no label ${label}`);
  }
});

test("Review shows the wait reason after queueing a job", () => {
  const review = readFileSync(new URL("../src/components/desktop/RecordingReview.tsx", import.meta.url), "utf8");
  assert.match(review, /const waitReason = await actions\.queuedJobWaitReason\?\.\(job\);/);
  assert.match(review, /queuedJobWaitReason: \(job\) => controller\.queuedJobWaitReason\(job\)/);
});
