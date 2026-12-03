// @req FR-122, FR-123
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  trackerErrorMessage,
  trackerLabel,
  trackerPayload,
  trackerPreviewRows,
  trackerSendNotice,
  trackerStatusLabel,
} from "../src/lib/taskTrackers.ts";
import { dispatchStatusLabel } from "../src/lib/taskDispatch.ts";

const section = readFileSync("src/components/desktop/TrackerDispatchSection.tsx", "utf8");
const panel = readFileSync("src/components/desktop/MeetingTasksPanel.tsx", "utf8");
const api = readFileSync("src/tauri.ts", "utf8");
const rust = readFileSync("src-tauri/src/task_trackers.rs", "utf8");
const lib = readFileSync("src-tauri/src/lib.rs", "utf8");
const production = rust.slice(0, rust.search(/#\[cfg\(test\)\]\s*\nmod /));

test("each tracker is off unless its own flag and the dispatch flag are on", () => {
  assert.match(lib, /\("FUNG_TASK_DISPATCH_TRELLO", "trello"\)/);
  assert.match(lib, /\("FUNG_TASK_DISPATCH_NOTION", "notion"\)/);
  const flags = lib.slice(lib.indexOf("fn enabled_task_trackers("));
  assert.match(flags.slice(0, 300), /FUNG_TASK_DISPATCH"\)\.as_deref\(\), Ok\("1"\)\)/);
  for (const command of [
    "get_tracker_destination",
    "save_tracker_destination",
    "delete_tracker_destination",
    "tracker_destination_options",
    "tracker_dispatch_preview",
    "tracker_dispatch_send",
    "open_tracker_task",
  ]) {
    const body = lib.slice(lib.indexOf(`fn ${command}(`));
    assert.match(body.slice(0, 700), /require_tracker\(&state, &kind\)\?/, `${command} must check the flag`);
  }
  assert.match(panel, /taskDispatchTrackers\(\)\.then/);
});

test("the webview never talks to Trello or Notion itself", () => {
  for (const source of [section, panel]) {
    assert.doesNotMatch(source, /fetch\(|XMLHttpRequest|WebSocket|window\.open/);
  }
  assert.match(api, /invoke<TrackerSendOutcome>\("tracker_dispatch_send", \{ projectId, recordingId, kind, previewHash, retryTaskIds \}\)/);
});

test("only the fixed hosts and endpoints, over pinned https", () => {
  assert.match(production, /const TRELLO_ORIGIN: &str = "https:\/\/api\.trello\.com";/);
  assert.match(production, /const NOTION_ORIGIN: &str = "https:\/\/api\.notion\.com";/);
  assert.match(production, /const TRELLO_CARDS_PATH: &str = "\/1\/cards";/);
  assert.match(production, /const NOTION_PAGES_PATH: &str = "\/v1\/pages";/);
  assert.match(production, /if !endpoint_allowed\(kind, request\.method, &request\.url\)/);
  assert.match(production, /task_dispatch::pinned_client\(\)/);
  assert.doesNotMatch(production, /danger_accept_invalid|client\.(patch|delete|put)\(/);
});

test("the flow is setup, test, preview, then one approval", () => {
  const test = section.indexOf("ทดสอบการเชื่อมต่อ</button>");
  const preview = section.indexOf("ดูข้อมูลที่จะส่ง");
  const send = section.indexOf("onClick={() => send(preview)}");
  assert.ok(test > 0 && preview > 0 && send > 0);
  assert.match(section, /ข้อมูลด้านล่างคือทั้งหมดที่จะออกจากเครื่อง/);
  assert.match(section, /ตรวจแล้วว่ายังไม่มี ส่งอีกครั้ง/, "unknown sends are resent only on an explicit pick");
});

test("form payload keeps stored credentials when left empty", () => {
  const form = { container: " https://trello.com/b/AbCd1234/x ", target: "", dateProperty: "Due", apiKey: " ", token: "" };
  assert.deepEqual(trackerPayload("trello", form), {
    label: null,
    container: "https://trello.com/b/AbCd1234/x",
    target: null,
    dateProperty: null,
    apiKey: null,
    token: null,
  });
  assert.equal(trackerPayload("notion", form).dateProperty, "Due");
  assert.equal(trackerPayload("notion", { ...form, apiKey: "k" }).apiKey, null);
});

test("labels, rows and notices read in Thai", () => {
  const options = { containerName: "ทีม", lists: [{ id: "l1", name: "To do" }], dataSources: [] };
  assert.equal(trackerLabel("trello", options, "l1"), "Trello · ทีม / To do");
  assert.equal(trackerLabel("notion", null, ""), "Notion");
  const source = (id, name) => ({ id, name, titleProperty: "Name", dateProperties: [] });
  const one = { containerName: "งาน", lists: [], dataSources: [source("d1", "Tasks")] };
  assert.equal(trackerLabel("notion", one, "d1"), "Notion · งาน");
  const two = { ...one, dataSources: [source("d1", "Tasks"), source("d2", "Bugs")] };
  assert.equal(trackerLabel("notion", two, "d2"), "Notion · งาน / Bugs");
  const rows = trackerPreviewRows({ items: [{ taskId: "t", taskRevision: 1, reference: "fung-1", title: "A", assignee: null, dueDate: "2026-12-05", priority: "high", body: {} }] });
  assert.deepEqual(rows, [{ title: "A", assignee: "—", due: "2026-12-05", priority: "สูง", reference: "fung-1" }]);
  assert.equal(
    trackerSendNotice("trello", { sent: 1, failed: 1, unknown: 0, notAttempted: 1, stoppedCode: "trello_rate_limited" }),
    "ส่งไป Trello แล้ว 1 งาน · ไม่สำเร็จ 1 งาน · ยังไม่ได้ส่ง 1 งาน — Trello จำกัดจำนวนคำขอ รอสักครู่แล้วส่งงานที่เหลือ",
  );
  assert.match(trackerErrorMessage(new Error("invalid input: notion_not_found")), /เชิญ integration/);
  assert.match(trackerErrorMessage("trello_auth"), /^Trello ไม่รับ token/);
  assert.equal(trackerErrorMessage("other"), "ส่งงานไม่สำเร็จ ลองอีกครั้ง");
  const base = { taskId: "t", taskRevision: 1, externalRef: null, externalUrl: null, errorCode: null, finishedAt: null };
  assert.equal(trackerStatusLabel({ ...base, targetKind: "notion", status: "sent" }), "ส่งไป Notion แล้ว");
  assert.match(trackerStatusLabel({ ...base, targetKind: "trello", status: "unknown" }), /^ไม่แน่ใจว่าส่งถึง Trello ไหม/);
  assert.equal(dispatchStatusLabel({ ...base, targetKind: "trello", status: "sent" }), "ส่งไป Trello แล้ว");
  assert.equal(dispatchStatusLabel({ ...base, targetKind: "zuri", status: "sent" }), "ส่งเข้า Zuri แล้ว");
});
