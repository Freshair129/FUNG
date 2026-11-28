// @req FR-118, FR-119
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  draftFromProposal,
  draftPayload,
  draftProblem,
  dueDateLabel,
  emptyDraft,
  meetingTaskErrorMessage,
} from "../src/lib/meetingTasks.ts";

const api = readFileSync("src/tauri.ts", "utf8");
const panel = readFileSync("src/components/desktop/MeetingTasksPanel.tsx", "utf8");
const review = readFileSync("src/components/desktop/RecordingReview.tsx", "utf8");
const rust = readFileSync("src-tauri/src/meeting_tasks.rs", "utf8");
const app = readFileSync("src/App.tsx", "utf8");

const proposal = {
  sourceNodeId: "ai:a1",
  title: "ส่งงบประมาณ",
  ownerHint: "Somchai",
  confidence: 0.8,
  evidenceSegmentIds: ["s1"],
};

test("a proposal draft never pre-fills the AI's owner guess", () => {
  const draft = draftFromProposal(proposal);
  assert.equal(draft.title, "ส่งงบประมาณ");
  assert.equal(draft.assigneeLabel, "");
  assert.equal(draft.priority, "normal");
  assert.match(panel, /AI คาดว่า/, "the guess is shown as a hint instead");
});

test("draft validation mirrors the Rust limits", () => {
  assert.equal(draftProblem({ ...emptyDraft(), title: "   " }), "ใส่ชื่องานก่อน");
  assert.equal(draftProblem({ ...emptyDraft(), title: "ก".repeat(200) }), null);
  assert.match(draftProblem({ ...emptyDraft(), title: "ก".repeat(201) }) ?? "", /200/);
  assert.equal(draftProblem({ ...emptyDraft(), title: "x", dueDate: "2026-02-30" }), "วันกำหนดส่งไม่ถูกต้อง");
  assert.equal(draftProblem({ ...emptyDraft(), title: "x", dueDate: "2026-12-05" }), null);
  assert.match(rust, /MAX_TITLE_CHARS: usize = 200/);
  assert.match(rust, /MAX_DESCRIPTION_CHARS: usize = 2000/);
  assert.match(rust, /MAX_ASSIGNEE_CHARS: usize = 120/);
});

test("the payload trims text and sends empty fields as null", () => {
  assert.deepEqual(
    draftPayload({ title: "  งาน  ", description: " ", assigneeLabel: " Nok ", dueDate: "", priority: "high" }),
    { title: "งาน", description: null, assigneeLabel: "Nok", dueDate: null, priority: "high" },
  );
});

test("due dates and errors read in Thai", () => {
  assert.equal(dueDateLabel(null), "ไม่มีกำหนดส่ง");
  assert.match(dueDateLabel("2026-12-05"), /^ส่ง /);
  assert.equal(
    meetingTaskErrorMessage(new Error("invalid input: the task changed since it was opened; reload and try again")),
    "งานนี้ถูกแก้ไปแล้ว โหลดใหม่แล้วลองอีกครั้ง",
  );
  assert.equal(meetingTaskErrorMessage("boom"), "บันทึกงานไม่สำเร็จ ลองอีกครั้ง");
});

test("task commands are scoped to a project and recording and stay local", () => {
  assert.match(api, /export async function listRecordingMeetingTasks\(projectId: string, recordingId: string\)/);
  assert.match(api, /invoke<MeetingTask>\("confirm_meeting_task_proposal", \{ projectId, recordingId, sourceNodeId/);
  assert.match(api, /invoke<MeetingTask>\("update_meeting_task", \{ projectId, taskId, expectedRevision/);
  // P1 has no network path: neither the panel nor the Rust module may fetch.
  assert.doesNotMatch(panel, /fetch\(|XMLHttpRequest|WebSocket/);
  assert.doesNotMatch(rust, /reqwest|TcpStream|ureq|hyper::/);
});

test("the review insights expose a keyboard-reachable Tasks tab", () => {
  assert.match(review, /\["tasks", "งาน"\]/);
  assert.match(review, /id="review-insight-panel-tasks"/);
  assert.match(review, /const INSIGHT_TABS: readonly InsightTab\[\] = \["summary", "tasks", "ask"\]/);
  // App supplies the panel so RecordingReview keeps its narrow import set.
  assert.match(app, /renderTasksPanel=\{\(key\) => \(\s*<MeetingTasksPanel projectId=\{key\?\.projectId \?\? null\} recordingId=\{key\?\.recordingId \?\? null\} \/>/);
});
