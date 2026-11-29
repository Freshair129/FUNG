// @req FR-118, FR-119
// @spec docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md §4
// @tested tests/meetingTasks.test.mjs
//
// Shapes and pure rules for confirmed meeting tasks. The Rust side
// (`meeting_tasks.rs`) is the authority; these mirror its limits so the form
// can say what is wrong before a round trip.

export type MeetingTaskPriority = "low" | "normal" | "high";

export type MeetingTaskProposal = {
  sourceNodeId: string;
  title: string;
  ownerHint: string | null;
  confidence: number | null;
  evidenceSegmentIds: string[];
};

export type MeetingTask = {
  id: string;
  projectId: string;
  recordingId: string;
  sourceNodeId: string | null;
  title: string;
  description: string | null;
  assigneeLabel: string | null;
  dueDate: string | null;
  priority: MeetingTaskPriority;
  status: "confirmed" | "rejected" | "cancelled";
  evidenceSegmentIds: string[];
  revision: number;
  confirmedAt: string;
  updatedAt: string;
};

export type RecordingMeetingTasks = {
  proposals: MeetingTaskProposal[];
  tasks: MeetingTask[];
  assigneeSuggestions: string[];
};

export type MeetingTaskDraft = {
  title: string;
  description: string;
  assigneeLabel: string;
  dueDate: string;
  priority: MeetingTaskPriority;
};

export const MEETING_TASK_LIMITS = {
  title: 200,
  description: 2000,
  assignee: 120,
} as const;

export const EMPTY_RECORDING_MEETING_TASKS: RecordingMeetingTasks = {
  proposals: [],
  tasks: [],
  assigneeSuggestions: [],
};

export const PRIORITY_OPTIONS: ReadonlyArray<{ value: MeetingTaskPriority; label: string }> = [
  { value: "high", label: "สำคัญมาก" },
  { value: "normal", label: "ปกติ" },
  { value: "low", label: "ไม่เร่ง" },
];

export function priorityLabel(priority: MeetingTaskPriority): string {
  return PRIORITY_OPTIONS.find((option) => option.value === priority)?.label ?? "ปกติ";
}

/**
 * A proposal becomes an editable draft. The AI's owner guess is deliberately
 * left out: it is shown as a hint, and the person types or picks the owner.
 */
export function draftFromProposal(proposal: MeetingTaskProposal): MeetingTaskDraft {
  return { title: proposal.title, description: "", assigneeLabel: "", dueDate: "", priority: "normal" };
}

export function draftFromTask(task: MeetingTask): MeetingTaskDraft {
  return {
    title: task.title,
    description: task.description ?? "",
    assigneeLabel: task.assigneeLabel ?? "",
    dueDate: task.dueDate ?? "",
    priority: task.priority,
  };
}

export function emptyDraft(): MeetingTaskDraft {
  return { title: "", description: "", assigneeLabel: "", dueDate: "", priority: "normal" };
}

function isIsoDate(value: string): boolean {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
  const date = new Date(`${value}T00:00:00Z`);
  return !Number.isNaN(date.getTime()) && date.toISOString().slice(0, 10) === value;
}

/** Thai message for the first problem in a draft, or null when it is valid. */
export function draftProblem(draft: MeetingTaskDraft): string | null {
  const title = draft.title.trim();
  if (title.length === 0) return "ใส่ชื่องานก่อน";
  if ([...title].length > MEETING_TASK_LIMITS.title) return `ชื่องานยาวได้ไม่เกิน ${MEETING_TASK_LIMITS.title} ตัวอักษร`;
  if ([...draft.description.trim()].length > MEETING_TASK_LIMITS.description) {
    return `รายละเอียดยาวได้ไม่เกิน ${MEETING_TASK_LIMITS.description} ตัวอักษร`;
  }
  if ([...draft.assigneeLabel.trim()].length > MEETING_TASK_LIMITS.assignee) {
    return `ชื่อผู้รับผิดชอบยาวได้ไม่เกิน ${MEETING_TASK_LIMITS.assignee} ตัวอักษร`;
  }
  const due = draft.dueDate.trim();
  if (due.length > 0 && !isIsoDate(due)) return "วันกำหนดส่งไม่ถูกต้อง";
  return null;
}

/** The payload the Tauri commands expect; empty text becomes null. */
export function draftPayload(draft: MeetingTaskDraft): {
  title: string;
  description: string | null;
  assigneeLabel: string | null;
  dueDate: string | null;
  priority: MeetingTaskPriority;
} {
  const optional = (value: string) => {
    const trimmed = value.trim();
    return trimmed.length > 0 ? trimmed : null;
  };
  return {
    title: draft.title.trim(),
    description: optional(draft.description),
    assigneeLabel: optional(draft.assigneeLabel),
    dueDate: optional(draft.dueDate),
    priority: draft.priority,
  };
}

const dueDateFormat = new Intl.DateTimeFormat("th-TH", { day: "numeric", month: "short", year: "numeric", timeZone: "UTC" });

export function dueDateLabel(value: string | null): string {
  if (!value || !isIsoDate(value)) return "ไม่มีกำหนดส่ง";
  return `ส่ง ${dueDateFormat.format(new Date(`${value}T00:00:00Z`))}`;
}

/** Turns a Rust error string into a short Thai message for the panel. */
export function meetingTaskErrorMessage(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error ?? "");
  if (text.includes("changed since it was opened")) return "งานนี้ถูกแก้ไปแล้ว โหลดใหม่แล้วลองอีกครั้ง";
  if (text.includes("already reviewed") || text.includes("already confirmed")) return "ข้อเสนอนี้ถูกตรวจไปแล้ว";
  if (text.includes("not found")) return "ไม่พบรายการนี้ในบันทึกนี้แล้ว";
  if (text.includes("due date")) return "วันกำหนดส่งไม่ถูกต้อง";
  if (text.includes("title")) return "ชื่องานไม่ถูกต้อง";
  return "บันทึกงานไม่สำเร็จ ลองอีกครั้ง";
}
