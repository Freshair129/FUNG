// @req FR-121, FR-123
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  destinationPayload,
  dispatchErrorMessage,
  dispatchStatusLabel,
  previewRows,
  taskDispatchUiEnabled,
} from "../src/lib/taskDispatch.ts";

const section = readFileSync("src/components/desktop/TaskDispatchSection.tsx", "utf8");
const panel = readFileSync("src/components/desktop/MeetingTasksPanel.tsx", "utf8");
const api = readFileSync("src/tauri.ts", "utf8");
const rust = readFileSync("src-tauri/src/task_dispatch.rs", "utf8");
const lib = readFileSync("src-tauri/src/lib.rs", "utf8");

test("sending is off unless both the build flag and the native flag are on", () => {
  assert.equal(taskDispatchUiEnabled({}), false);
  assert.equal(taskDispatchUiEnabled({ VITE_FUNG_TASK_DISPATCH: "1" }), true);
  assert.match(panel, /taskDispatchUiEnabled\(import\.meta\.env/);
  assert.match(panel, /taskDispatchEnabled\(\)\.then\(setDispatchOn\)/);
  assert.match(lib, /task_dispatch_enabled: matches!\(env::var\("FUNG_TASK_DISPATCH"\)\.as_deref\(\), Ok\("1"\)\)/);
  for (const command of ["get_task_destination", "save_task_destination", "delete_task_destination", "task_dispatch_preview", "task_dispatch_status", "task_dispatch_dry_run", "task_dispatch_commit"]) {
    const body = lib.slice(lib.indexOf(`fn ${command}(`));
    assert.match(body.slice(0, 600), /require_task_dispatch\(&state\)\?/, `${command} must check the flag`);
  }
});

test("the webview never talks to Zuri itself", () => {
  assert.doesNotMatch(section, /fetch\(|XMLHttpRequest|WebSocket/);
  assert.doesNotMatch(panel, /fetch\(|XMLHttpRequest|WebSocket/);
  assert.match(api, /invoke<DryRunOutcome>\("task_dispatch_dry_run", \{ projectId, recordingId, previewHash \}\)/);
  assert.match(api, /invoke<CommitOutcome>\("task_dispatch_commit", \{ projectId, recordingId, previewHash \}\)/);
});

test("the send flow is preview, then dry-run, then commit", () => {
  const preview = section.indexOf("ดูข้อมูลที่จะส่ง");
  const check = section.indexOf("ตรวจกับ Zuri</button>");
  const send = section.indexOf("ส่งเข้า Zuri</button>");
  assert.ok(preview > 0 && check > 0 && send > 0);
  assert.match(section, /step\.kind === "checked" && step\.outcome\.valid \?/, "send appears only after a valid dry-run");
  assert.match(section, /ข้อมูลด้านล่างคือทั้งหมดที่จะออกจากเครื่อง/);
});

test("the Rust client is pinned to https, two paths, no proxy and no redirects", () => {
  const production = rust.slice(0, rust.search(/#\[cfg\(test\)\]\s*\nmod /));
  assert.match(production, /\.https_only\(true\)/);
  assert.match(production, /\.redirect\(reqwest::redirect::Policy::none\(\)\)/);
  assert.match(production, /\.no_proxy\(\)/);
  assert.match(production, /const DRY_RUN_PATH: &str = "\/api\/import\/meeting-actions\/dry-run";/);
  assert.match(production, /const COMMIT_PATH: &str = "\/api\/import\/meeting-actions\/commit";/);
  assert.doesNotMatch(production, /danger_accept_invalid/);
});

test("an empty key keeps the stored one and codes read in Thai", () => {
  assert.deepEqual(
    destinationPayload({ baseUrl: " https://z.example.com ", workspaceCode: " WS ", projectCode: "", workstreamCode: " ", token: "" }),
    { baseUrl: "https://z.example.com", workspaceCode: "WS", projectCode: null, workstreamCode: null, token: null },
  );
  assert.match(dispatchErrorMessage(new Error("invalid input: zuri_identity_not_linked")), /ยังไม่ถูกผูก/);
  // The outcome of a timed-out commit is unknown: never promise it is safe.
  assert.match(dispatchErrorMessage("invalid input: zuri_timeout"), /ไม่แน่ใจว่างานถูกบันทึกหรือยัง/);
  assert.match(dispatchErrorMessage("invalid input: zuri_key_invalid"), /apik_/);
  const unknown = { taskId: "t", taskRevision: 1, status: "unknown", externalRef: null, errorCode: "zuri_timeout", finishedAt: null };
  assert.match(dispatchStatusLabel(unknown), /^ไม่แน่ใจว่าส่งถึง Zuri ไหม/);
  assert.match(dispatchStatusLabel({ ...unknown, errorCode: "zuri_idempotency_conflict" }), /เคยรับงานชุดนี้ไปแล้ว/);
  assert.equal(dispatchErrorMessage("something else"), "ส่งงานไม่สำเร็จ ลองอีกครั้ง");
  assert.equal(dispatchStatusLabel({ taskId: "t", taskRevision: 1, status: "sent", externalRef: null, errorCode: null, finishedAt: null }), "ส่งเข้า Zuri แล้ว");
});

test("the preview table names fields only, never transcript text", () => {
  const rows = previewRows({
    destination: { host: "z.example.com" },
    previewHash: "h",
    idempotencyKey: "k",
    taskIds: ["mtask:a"],
    alreadySentTaskIds: [],
    intake: {
      schemaVersion: "meeting-action-intake.v1",
      scope: { workspaceCode: "WS" },
      meeting: { meetingId: "r1", recordingId: "r1", transcriptRevision: "x" },
      actions: [{ actionId: "mtask:a", title: "ส่งงบ", assignee: { sourceUserId: "fung-name:nok", displayName: "Nok" }, targetAt: "2026-12-05", evidence: [{ type: "TIMESTAMP", ref: "s1", startMs: 0, endMs: 10 }] }],
    },
  });
  assert.deepEqual(rows, [{ title: "ส่งงบ", assignee: "Nok", due: "2026-12-05", evidence: "1 ช่วงเวลา (ไม่มีข้อความ)" }]);
});
