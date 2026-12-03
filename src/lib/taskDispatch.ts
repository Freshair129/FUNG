// @req FR-121, FR-123
// @spec docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md §6.2, §8
// @tested tests/taskDispatch.test.mjs
//
// Shapes and Thai copy for sending confirmed tasks to Zuri. All network calls
// happen in Rust (`task_dispatch.rs`); the webview only reads results.

import { trackerStatusLabel } from "./taskTrackers.ts";

export type TaskDestination = {
  id: string;
  projectId: string;
  kind: "zuri";
  label: string;
  baseUrl: string;
  host: string;
  workspaceCode: string;
  projectCode: string | null;
  workstreamCode: string | null;
  sourceUserId: string;
  hasToken: boolean;
  updatedAt: string;
};

export type TaskDestinationForm = {
  baseUrl: string;
  workspaceCode: string;
  projectCode: string;
  workstreamCode: string;
  token: string;
};

export type ZuriIntakeAction = {
  actionId: string;
  title: string;
  description?: string;
  assignee?: { sourceUserId: string; displayName?: string };
  targetAt?: string;
  evidence?: Array<{ type: string; ref: string; startMs?: number; endMs?: number; quote?: string }>;
};

export type DispatchPreview = {
  destination: TaskDestination;
  previewHash: string;
  idempotencyKey: string;
  intake: {
    schemaVersion: string;
    scope: { workspaceCode: string; projectCode?: string; workstreamCode?: string };
    meeting: { meetingId: string; recordingId: string; transcriptRevision: string; title?: string };
    actions: ZuriIntakeAction[];
  } & Record<string, unknown>;
  taskIds: string[];
  alreadySentTaskIds: string[];
};

export type TaskDispatchStatus = {
  taskId: string;
  /** `zuri`, `trello` or `notion`: one status per task and destination kind. */
  targetKind: string;
  taskRevision: number;
  status: "checked" | "sent" | "failed" | "sending" | "unknown";
  externalRef: string | null;
  externalUrl: string | null;
  errorCode: string | null;
  finishedAt: string | null;
};

export type DryRunOutcome = {
  valid: boolean;
  warnings: Array<{ code: string; message: string }>;
  errors: string[];
  taskCount: number;
};

export type CommitOutcome = {
  committed: boolean;
  replay: boolean;
  externalRef: string | null;
  errors: string[];
  taskCount: number;
};

export function taskDispatchUiEnabled(env: Record<string, unknown> | undefined): boolean {
  return env?.VITE_FUNG_TASK_DISPATCH === "1";
}

export function destinationForm(destination: TaskDestination | null): TaskDestinationForm {
  return {
    baseUrl: destination?.baseUrl ?? "",
    workspaceCode: destination?.workspaceCode ?? "",
    projectCode: destination?.projectCode ?? "",
    workstreamCode: destination?.workstreamCode ?? "",
    token: "",
  };
}

/** The payload for `save_task_destination`. An empty key keeps the stored one. */
export function destinationPayload(form: TaskDestinationForm): {
  baseUrl: string;
  workspaceCode: string;
  projectCode: string | null;
  workstreamCode: string | null;
  token: string | null;
} {
  const optional = (value: string) => (value.trim().length > 0 ? value.trim() : null);
  return {
    baseUrl: form.baseUrl.trim(),
    workspaceCode: form.workspaceCode.trim(),
    projectCode: optional(form.projectCode),
    workstreamCode: optional(form.workstreamCode),
    token: optional(form.token),
  };
}

const MESSAGES: Record<string, string> = {
  task_dispatch_disabled: "การส่งงานไประบบอื่นยังปิดอยู่ในเครื่องนี้",
  destination_missing: "ยังไม่ได้ตั้งค่าปลายทาง Zuri ของโปรเจกต์นี้",
  nothing_to_send: "ไม่มีงานที่ยืนยันแล้วและยังไม่ได้ส่ง",
  too_many_tasks: "ส่งได้ครั้งละไม่เกิน 200 งาน",
  preview_mismatch: "งานถูกแก้หลังดูตัวอย่าง ดูตัวอย่างใหม่ก่อนส่ง",
  dry_run_required: "ต้องตรวจกับ Zuri ก่อนส่ง",
  token_missing: "ไม่พบ API key ของ Zuri ในเครื่อง ใส่ใหม่ในการตั้งค่า",
  token_required: "ใส่ API key ของ Zuri",
  token_invalid: "API key มีรูปแบบไม่ถูกต้อง",
  zuri_key_invalid: "ใช้ API key ของ Zuri ที่ขึ้นต้นด้วย apik_",
  keyring_unavailable: "เปิดที่เก็บรหัสของระบบไม่ได้",
  base_url_invalid: "ที่อยู่ Zuri ไม่ถูกต้อง",
  base_url_not_https: "ที่อยู่ Zuri ต้องขึ้นต้นด้วย https://",
  base_url_has_credentials: "ที่อยู่ Zuri ต้องไม่มีชื่อผู้ใช้หรือรหัสผ่านอยู่ใน URL",
  base_url_has_query: "ที่อยู่ Zuri ต้องไม่มี ? หรือ # ต่อท้าย",
  workspace_code_required: "ใส่รหัส workspace ของ Zuri",
  workspace_code_invalid: "รหัส workspace ใช้ได้เฉพาะ A–Z, 0–9, -, _ และ .",
  project_code_invalid: "รหัส project ใช้ได้เฉพาะ A–Z, 0–9, -, _ และ .",
  workstream_code_invalid: "รหัส workstream ใช้ได้เฉพาะ A–Z, 0–9, -, _ และ .",
  workstream_needs_project: "ใส่รหัส project ด้วยเมื่อระบุ workstream",
  label_invalid: "ชื่อปลายทางยาวเกินไป",
  zuri_auth: "Zuri ไม่รับ API key นี้ (อาจหมดอายุหรือถูกยกเลิก)",
  zuri_identity_not_linked: "ผู้ใช้ FUNG นี้ยังไม่ถูกผูกกับคนใน Zuri ให้ owner ผูก id ด้านล่างก่อน",
  zuri_target: "ไม่พบ workspace นี้ใน Zuri หรือไม่มีสิทธิ์",
  zuri_scope: "รหัส workspace / project / workstream ไม่ตรงกับข้อมูลใน Zuri",
  zuri_mode: "workspace หรือ workstream นี้รับงานจากการประชุมไม่ได้",
  zuri_contract: "ข้อมูลไม่ตรงกับรูปแบบที่ Zuri รับ (ปัญหาฝั่ง FUNG)",
  zuri_forbidden: "Zuri ไม่อนุญาตคำขอนี้",
  zuri_rate_limited: "ส่งถี่เกินไป รอสักครู่แล้วลองใหม่",
  zuri_server: "Zuri ขัดข้อง ไม่แน่ใจว่างานถูกบันทึกหรือยัง ตรวจใน Zuri ก่อนส่งอีกครั้ง",
  zuri_redirected: "Zuri ตอบกลับให้ไปที่อื่น FUNG ไม่ตามไป ตรวจที่อยู่ Zuri",
  zuri_timeout: "Zuri ไม่ตอบภายในเวลาที่กำหนด ไม่แน่ใจว่างานถูกบันทึกหรือยัง ตรวจใน Zuri ก่อนส่งอีกครั้ง",
  zuri_no_reply: "ส่งไปแล้วแต่ไม่ได้คำตอบจาก Zuri ไม่แน่ใจว่างานถูกบันทึกหรือยัง ตรวจใน Zuri ก่อนส่งอีกครั้ง",
  zuri_unreachable: "เชื่อมต่อ Zuri ไม่ได้ ตรวจอินเทอร์เน็ตหรือที่อยู่ Zuri",
  zuri_response_too_large: "คำตอบจาก Zuri ใหญ่ผิดปกติ จึงไม่อ่าน",
  zuri_client: "เตรียมการเชื่อมต่อไม่สำเร็จ",
  zuri_idempotency_conflict: "Zuri เคยรับงานชุดนี้ไปแล้ว ตรวจใน Zuri ว่างานครบไหม",
  zuri_rejected: "Zuri ไม่รับงานชุดนี้",
  task_dispatch_interrupted: "การส่งถูกขัดจังหวะ ลองใหม่",
};

/** Thai message for an error code from Rust (`invalid input: <code>`). */
export function dispatchErrorMessage(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error ?? "");
  const code = text.replace(/^invalid input:\s*/, "").trim();
  return MESSAGES[code] ?? "ส่งงานไม่สำเร็จ ลองอีกครั้ง";
}

export function dispatchStatusLabel(status: TaskDispatchStatus | undefined): string | null {
  if (!status) return null;
  if (status.targetKind && status.targetKind !== "zuri") return trackerStatusLabel(status);
  if (status.status === "sent") return "ส่งเข้า Zuri แล้ว";
  if (status.status === "failed") return `ส่งไม่สำเร็จ · ${MESSAGES[status.errorCode ?? ""] ?? "ลองใหม่"}`;
  if (status.status === "unknown" || status.status === "sending") {
    return status.errorCode === "zuri_idempotency_conflict"
      ? `ไม่แน่ใจว่าส่งเข้า Zuri ครบไหม · ${MESSAGES.zuri_idempotency_conflict}`
      : "ไม่แน่ใจว่าส่งถึง Zuri ไหม · ตรวจใน Zuri ก่อนส่งอีกครั้ง";
  }
  return "ตรวจกับ Zuri แล้ว รอส่ง";
}

/** The fields that leave the machine, one row per task, for the preview. */
export function previewRows(preview: DispatchPreview): Array<{ title: string; assignee: string; due: string; evidence: string }> {
  return preview.intake.actions.map((action) => ({
    title: action.title,
    assignee: action.assignee?.displayName ?? "—",
    due: action.targetAt ?? "—",
    evidence: `${(action.evidence ?? []).length} ช่วงเวลา (ไม่มีข้อความ)`,
  }));
}
