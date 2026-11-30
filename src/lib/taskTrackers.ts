// @req FR-122, FR-123
// @spec docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md §6.1, §7, §8
// @tested tests/taskTrackers.test.mjs
//
// Shapes and Thai copy for sending confirmed tasks to Trello and Notion. All
// network calls happen in Rust (`task_trackers.rs`); the webview only reads
// results and never sees the stored credentials.

import type { TaskDispatchStatus } from "./taskDispatch.ts";

export type TrackerKind = "trello" | "notion";

export const TRACKER_NAMES: Record<TrackerKind, string> = { trello: "Trello", notion: "Notion" };

export type TrackerDestination = {
  id: string;
  projectId: string;
  kind: TrackerKind;
  label: string;
  host: string;
  containerId: string;
  target: string | null;
  dateProperty: string | null;
  hasCredentials: boolean;
  ready: boolean;
  updatedAt: string;
};

export type TrackerDestinationForm = {
  container: string;
  target: string;
  dateProperty: string;
  apiKey: string;
  token: string;
};

export type NotionDataSource = {
  id: string;
  name: string;
  titleProperty: string | null;
  dateProperties: string[];
};

export type TrackerOptions = {
  containerName: string | null;
  /** Trello: the open lists of the board. */
  lists: Array<{ id: string; name: string }>;
  /** Notion: the database's data sources; the task goes into one of them. */
  dataSources: NotionDataSource[];
};

export type TrackerPreviewItem = {
  taskId: string;
  taskRevision: number;
  reference: string;
  title: string;
  assignee: string | null;
  dueDate: string | null;
  priority: string;
  body: Record<string, unknown>;
};

export type TrackerPreview = {
  destination: TrackerDestination;
  method: string;
  endpoint: string;
  previewHash: string;
  items: TrackerPreviewItem[];
  alreadySentTaskIds: string[];
  unknownTaskIds: string[];
  deferredTaskIds: string[];
};

export type TrackerSendOutcome = {
  sent: number;
  failed: number;
  unknown: number;
  notAttempted: number;
  stoppedCode: string | null;
};

export function isTrackerKind(value: unknown): value is TrackerKind {
  return value === "trello" || value === "notion";
}

export function trackerForm(destination: TrackerDestination | null): TrackerDestinationForm {
  return {
    container: destination?.containerId ?? "",
    target: destination?.target ?? "",
    dateProperty: destination?.dateProperty ?? "",
    apiKey: "",
    token: "",
  };
}

/** The payload for `save_tracker_destination`. Empty credentials keep the stored ones. */
export function trackerPayload(kind: TrackerKind, form: TrackerDestinationForm, label?: string | null): {
  label: string | null;
  container: string;
  target: string | null;
  dateProperty: string | null;
  apiKey: string | null;
  token: string | null;
} {
  const optional = (value: string) => (value.trim().length > 0 ? value.trim() : null);
  return {
    label: label ? label.slice(0, 80) : null,
    container: form.container.trim(),
    target: optional(form.target),
    dateProperty: kind === "notion" ? optional(form.dateProperty) : null,
    apiKey: kind === "trello" ? optional(form.apiKey) : null,
    token: optional(form.token),
  };
}

/** A readable destination name built from the test result, e.g. "Trello · ทีม / To do". */
export function trackerLabel(kind: TrackerKind, options: TrackerOptions | null, target: string): string {
  const name = TRACKER_NAMES[kind];
  if (!options?.containerName) return name;
  const list = kind === "trello"
    ? options.lists.find((item) => item.id === target)?.name
    : options.dataSources.length > 1 ? options.dataSources.find((item) => item.id === target)?.name : null;
  return list ? `${name} · ${options.containerName} / ${list}` : `${name} · ${options.containerName}`;
}

const PRIORITY: Record<string, string> = { high: "สูง", normal: "ปกติ", low: "ต่ำ" };

/** The fields that leave the machine, one row per task, for the preview. */
export function trackerPreviewRows(preview: TrackerPreview): Array<{ title: string; assignee: string; due: string; priority: string; reference: string }> {
  return preview.items.map((item) => ({
    title: item.title,
    assignee: item.assignee ?? "—",
    due: item.dueDate ?? "—",
    priority: PRIORITY[item.priority] ?? item.priority,
    reference: item.reference,
  }));
}

function perKind(code: string): { kind: TrackerKind; what: string } | null {
  const match = /^(trello|notion)_(.+)$/.exec(code);
  if (!match || !isTrackerKind(match[1])) return null;
  return { kind: match[1], what: match[2] };
}

const COMMON: Record<string, string> = {
  task_dispatch_disabled: "การส่งงานไประบบอื่นยังปิดอยู่ในเครื่องนี้",
  tracker_disabled: "ระบบปลายทางนี้ยังไม่เปิดใช้ในเครื่องนี้",
  tracker_kind_invalid: "ไม่รู้จักระบบปลายทางนี้",
  destination_missing: "ยังไม่ได้ตั้งค่าปลายทางของโปรเจกต์นี้",
  destination_incomplete: "กด \"ทดสอบการเชื่อมต่อ\" แล้วเลือกที่ลงงานให้ครบก่อน",
  nothing_to_send: "ไม่มีงานที่ยืนยันแล้วและยังไม่ได้ส่ง",
  preview_mismatch: "งานหรือการตั้งค่าถูกแก้หลังดูตัวอย่าง ดูตัวอย่างใหม่ก่อนส่ง",
  token_missing: "ไม่พบ token ในเครื่อง ใส่ใหม่ในการตั้งค่า",
  token_required: "ใส่ token ของระบบปลายทาง",
  token_invalid: "token มีรูปแบบไม่ถูกต้อง",
  keyring_unavailable: "เปิดที่เก็บรหัสของระบบไม่ได้",
  label_invalid: "ชื่อปลายทางยาวเกินไป",
  endpoint_not_allowed: "FUNG ไม่อนุญาตคำขอนี้",
  client_unavailable: "เตรียมการเชื่อมต่อไม่สำเร็จ",
  external_url_missing: "ไม่มีลิงก์ของงานนี้",
  open_failed: "เปิดลิงก์ไม่สำเร็จ",
  task_dispatch_interrupted: "การส่งถูกขัดจังหวะ ลองใหม่",
  trello_board_invalid: "ใส่ลิงก์บอร์ด Trello (https://trello.com/b/…) หรือรหัสบอร์ด",
  trello_list_invalid: "เลือกลิสต์จากรายการหลังทดสอบการเชื่อมต่อ",
  trello_key_and_token_required: "ใส่ทั้ง API key และ token ของ Trello",
  trello_key_invalid: "API key ของ Trello มีรูปแบบไม่ถูกต้อง",
  notion_database_invalid: "ใส่ลิงก์ database ของ Notion หรือรหัส database",
  notion_data_source_invalid: "เลือกแหล่งข้อมูลจากรายการหลังทดสอบการเชื่อมต่อ",
  notion_no_data_source: "database นี้ไม่มีแหล่งข้อมูลที่ integration เข้าถึงได้",
  notion_date_property_invalid: "ชื่อ property วันที่ไม่ถูกต้อง",
};

const PER_KIND: Record<string, (name: string) => string> = {
  auth: (name) => `${name} ไม่รับ token นี้ (อาจหมดอายุหรือถูกยกเลิก)`,
  forbidden: (name) => `${name} ไม่อนุญาตให้ token นี้เขียนที่ปลายทางนี้`,
  not_found: (name) => name === "Notion"
    ? "ไม่พบ database หรือยังไม่ได้เชิญ integration เข้า database นี้ (Connections ใน Notion)"
    : "ไม่พบบอร์ดหรือลิสต์นี้ใน Trello",
  conflict: (name) => `${name} มีการแก้ไขชนกัน ไม่แน่ใจว่างานถูกสร้างหรือยัง`,
  rate_limited: (name) => `${name} จำกัดจำนวนคำขอ รอสักครู่แล้วส่งงานที่เหลือ`,
  rejected: (name) => `${name} ไม่รับข้อมูลงานนี้`,
  server: (name) => `${name} ขัดข้อง ไม่แน่ใจว่างานถูกสร้างหรือยัง`,
  redirected: (name) => `${name} ตอบกลับให้ไปที่อื่น FUNG ไม่ตามไป`,
  timeout: (name) => `${name} ไม่ตอบภายในเวลาที่กำหนด ไม่แน่ใจว่างานถูกสร้างหรือยัง`,
  unreachable: (name) => `เชื่อมต่อ ${name} ไม่ได้ ตรวจอินเทอร์เน็ต`,
  response_too_large: (name) => `คำตอบจาก ${name} ใหญ่ผิดปกติ จึงไม่อ่าน`,
};

function codeMessage(code: string): string | null {
  if (COMMON[code]) return COMMON[code];
  const split = perKind(code);
  const message = split ? PER_KIND[split.what] : undefined;
  return split && message ? message(TRACKER_NAMES[split.kind]) : null;
}

/** Thai message for an error code from Rust (`invalid input: <code>`). */
export function trackerErrorMessage(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error ?? "");
  const code = text.replace(/^invalid input:\s*/, "").trim();
  return codeMessage(code) ?? "ส่งงานไม่สำเร็จ ลองอีกครั้ง";
}

export function trackerSendNotice(kind: TrackerKind, outcome: TrackerSendOutcome): string {
  const name = TRACKER_NAMES[kind];
  const n = (value: number) => value.toLocaleString("th-TH");
  const parts = [`ส่งไป ${name} แล้ว ${n(outcome.sent)} งาน`];
  if (outcome.failed > 0) parts.push(`ไม่สำเร็จ ${n(outcome.failed)} งาน`);
  if (outcome.unknown > 0) parts.push(`ไม่แน่ใจ ${n(outcome.unknown)} งาน`);
  if (outcome.notAttempted > 0) parts.push(`ยังไม่ได้ส่ง ${n(outcome.notAttempted)} งาน`);
  const reason = outcome.stoppedCode ? codeMessage(outcome.stoppedCode) : null;
  return reason ? `${parts.join(" · ")} — ${reason}` : parts.join(" · ");
}

/** The per-task status line under a confirmed task (§8). */
export function trackerStatusLabel(status: TaskDispatchStatus): string {
  const name = isTrackerKind(status.targetKind) ? TRACKER_NAMES[status.targetKind] : status.targetKind;
  if (status.status === "sent") return `ส่งไป ${name} แล้ว`;
  if (status.status === "unknown" || status.status === "sending") {
    return `ไม่แน่ใจว่าส่งถึง ${name} ไหม · ตรวจใน ${name} ก่อนส่งอีกครั้ง`;
  }
  return `ส่งไป ${name} ไม่สำเร็จ · ${codeMessage(status.errorCode ?? "") ?? "ลองใหม่"}`;
}
