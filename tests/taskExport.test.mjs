// @req FR-120
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  TASK_EXPORT_OPTIONS,
  exportFileName,
  taskExportErrorMessage,
  taskExportNotice,
} from "../src/lib/taskExport.ts";

const panel = readFileSync("src/components/desktop/MeetingTasksPanel.tsx", "utf8");
const api = readFileSync("src/tauri.ts", "utf8");
const rust = readFileSync("src-tauri/src/task_export.rs", "utf8");
const lib = readFileSync("src-tauri/src/lib.rs", "utf8");

test("two formats: Minute of Note .md and .csv, no .docx", () => {
  assert.deepEqual(TASK_EXPORT_OPTIONS.map((option) => option.format), ["minutes_md", "csv"]);
  assert.doesNotMatch(rust, /"docx"\s*=>/);
  assert.match(rust, /"csv" => Ok\(Self::Csv\)/);
  assert.match(rust, /"minutes_md" => Ok\(Self::MinutesMd\)/);
});

test("the webview never writes the file or picks the path itself", () => {
  assert.match(api, /invoke<TaskExportResult \| null>\("export_meeting_tasks", \{ projectId, recordingId, format \}\)/);
  assert.doesNotMatch(panel, /fetch\(|XMLHttpRequest|WebSocket|plugin-fs|writeTextFile/);
  const command = lib.slice(lib.indexOf("async fn export_meeting_tasks("));
  assert.match(command.slice(0, 2500), /\.save_file\(/);
  assert.match(command.slice(0, 2500), /task_export::write_export\(/);
});

test("export has no network path", () => {
  const production = rust.slice(0, rust.search(/#\[cfg\(test\)\]\s*\nmod /));
  assert.doesNotMatch(production, /reqwest|TcpStream|https?:\/\//);
});

test("CSV is Excel-safe and only confirmed tasks are exported", () => {
  assert.ok(rust.includes(String.raw`const UTF8_BOM: &str = "\u{feff}";`));
  assert.ok(rust.includes(String.raw`out.push_str("\r\n");`));
  assert.ok(rust.includes(String.raw`Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{value}")`));
  assert.match(rust, /\.filter\(\|task\| task\.status == "confirmed"\)/);
  assert.match(panel, /ไฟล์มีเฉพาะงานที่ยืนยันแล้ว/);
});

test("notices name the file, not the full path, and errors read in Thai", () => {
  assert.equal(exportFileName(String.raw`C:\Users\me\Docs\minute-of-note-r1.md`), "minute-of-note-r1.md");
  assert.equal(exportFileName("/home/me/tasks.csv"), "tasks.csv");
  assert.equal(taskExportNotice(null), "ยกเลิกการส่งออก");
  assert.equal(taskExportNotice({ path: "/x/tasks.csv", taskCount: 3 }), "ส่งออกแล้ว 3 งาน → tasks.csv");
  assert.match(taskExportErrorMessage(new Error("invalid input: nothing_to_export")), /ยังไม่มีงานที่ยืนยัน/);
  assert.match(taskExportErrorMessage("export_write_failed: denied"), /เขียนไฟล์ไม่สำเร็จ/);
  assert.equal(taskExportErrorMessage("other"), "ส่งออกไม่สำเร็จ ลองอีกครั้ง");
});
