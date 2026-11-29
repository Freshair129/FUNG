// @req FR-118, FR-119, FR-120
// @spec docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md §4, §5, §8
// @tested tests/meetingTasks.test.mjs
//
// Review, edit, assign, confirm or reject the AI's proposed tasks for one
// recording. Everything stays on this machine.

import { Check, ClipboardList, Download, ExternalLink, Pencil, Plus, Trash2, X } from "lucide-react";
import { useCallback, useEffect, useId, useRef, useState, type FormEvent } from "react";
import {
  cancelMeetingTask,
  confirmMeetingTaskProposal,
  createMeetingTask,
  exportMeetingTasks,
  listRecordingMeetingTasks,
  openTrackerTask,
  rejectMeetingTaskProposal,
  taskDispatchEnabled,
  taskDispatchStatus,
  taskDispatchTrackers,
  updateMeetingTask,
} from "../../tauri.ts";
import { dispatchStatusLabel, taskDispatchUiEnabled, type TaskDispatchStatus } from "../../lib/taskDispatch.ts";
import { TASK_EXPORT_OPTIONS, taskExportErrorMessage, taskExportNotice, type TaskExportFormat } from "../../lib/taskExport.ts";
import { TaskDispatchSection } from "./TaskDispatchSection.tsx";
import { TrackerDispatchSection } from "./TrackerDispatchSection.tsx";
import { TRACKER_NAMES, isTrackerKind, trackerErrorMessage, type TrackerKind } from "../../lib/taskTrackers.ts";
import {
  PRIORITY_OPTIONS,
  draftFromProposal,
  draftFromTask,
  draftProblem,
  dueDateLabel,
  emptyDraft,
  meetingTaskErrorMessage,
  priorityLabel,
  type MeetingTask,
  type MeetingTaskDraft,
  type MeetingTaskProposal,
  type RecordingMeetingTasks,
} from "../../lib/meetingTasks.ts";

type Editing =
  | { kind: "proposal"; proposal: MeetingTaskProposal }
  | { kind: "task"; task: MeetingTask }
  | { kind: "new" };

type LoadState =
  | { status: "idle" | "loading"; data: RecordingMeetingTasks | null; error: null }
  | { status: "ready"; data: RecordingMeetingTasks; error: null }
  | { status: "error"; data: RecordingMeetingTasks | null; error: string };

type MeetingTasksPanelProps = {
  projectId: string | null;
  recordingId: string | null;
};

function editingKey(editing: Editing | null): string | null {
  if (!editing) return null;
  if (editing.kind === "proposal") return `proposal:${editing.proposal.sourceNodeId}`;
  if (editing.kind === "task") return `task:${editing.task.id}`;
  return "new";
}

export function MeetingTasksPanel({ projectId, recordingId }: MeetingTasksPanelProps) {
  const [load, setLoad] = useState<LoadState>({ status: "idle", data: null, error: null });
  const [editing, setEditing] = useState<Editing | null>(null);
  const [draft, setDraft] = useState<MeetingTaskDraft>(emptyDraft);
  const [formError, setFormError] = useState<string | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [notice, setNotice] = useState<string>("");
  const [confirmAllPending, setConfirmAllPending] = useState(false);
  const [dispatchOn, setDispatchOn] = useState(false);
  const [dispatchStatuses, setDispatchStatuses] = useState<Map<string, TaskDispatchStatus[]>>(new Map());
  const [trackers, setTrackers] = useState<TrackerKind[]>([]);
  const requestRef = useRef(0);
  const formId = useId();
  const suggestionsId = `${formId}-assignees`;

  const reload = useCallback(async () => {
    if (!projectId || !recordingId) return;
    const request = ++requestRef.current;
    setLoad((current) => ({ status: "loading", data: current.data, error: null }));
    try {
      const data = await listRecordingMeetingTasks(projectId, recordingId);
      if (request === requestRef.current) setLoad({ status: "ready", data, error: null });
    } catch (error) {
      if (request === requestRef.current) {
        setLoad((current) => ({ status: "error", data: current.data, error: meetingTaskErrorMessage(error) }));
      }
    }
  }, [projectId, recordingId]);

  // Sending to Zuri needs both the build flag and the native flag.
  useEffect(() => {
    if (!taskDispatchUiEnabled(import.meta.env as Record<string, unknown> | undefined)) return;
    void taskDispatchEnabled().then(setDispatchOn).catch(() => setDispatchOn(false));
    void taskDispatchTrackers().then((kinds) => setTrackers(kinds.filter(isTrackerKind))).catch(() => setTrackers([]));
  }, []);

  const reloadDispatch = useCallback(async () => {
    if (!dispatchOn || !projectId || !recordingId) return;
    try {
      const statuses = await taskDispatchStatus(projectId, recordingId);
      const byTask = new Map<string, TaskDispatchStatus[]>();
      for (const status of statuses) byTask.set(status.taskId, [...(byTask.get(status.taskId) ?? []), status]);
      setDispatchStatuses(byTask);
    } catch {
      setDispatchStatuses(new Map());
    }
  }, [dispatchOn, projectId, recordingId]);

  useEffect(() => {
    void reloadDispatch();
  }, [reloadDispatch]);

  useEffect(() => {
    setEditing(null);
    setConfirmAllPending(false);
    setNotice("");
    void reload();
  }, [reload]);

  if (!projectId || !recordingId) {
    return <p className="meeting-tasks__empty"><ClipboardList size={22} aria-hidden="true" />เลือกบันทึกเพื่อดูงานจากการประชุม</p>;
  }

  const data = load.data;
  const proposals = data?.proposals ?? [];
  const tasks = data?.tasks ?? [];
  const suggestions = data?.assigneeSuggestions ?? [];
  const currentKey = editingKey(editing);

  const startEditing = (next: Editing) => {
    setConfirmAllPending(false);
    setFormError(null);
    setEditing(next);
    setDraft(next.kind === "proposal" ? draftFromProposal(next.proposal) : next.kind === "task" ? draftFromTask(next.task) : emptyDraft());
  };

  const run = async (key: string, action: () => Promise<void>, done: string) => {
    setBusy(key);
    setFormError(null);
    try {
      await action();
      setEditing(null);
      setNotice(done);
      await reload();
    } catch (error) {
      const message = meetingTaskErrorMessage(error);
      if (editing) setFormError(message);
      else setNotice(message);
    } finally {
      setBusy(null);
    }
  };

  // Export writes a file only after the native save dialog; nothing leaves the machine.
  const exportTasks = async (format: TaskExportFormat) => {
    setBusy(`export:${format}`);
    try {
      setNotice(taskExportNotice(await exportMeetingTasks(projectId, recordingId, format)));
    } catch (error) {
      setNotice(taskExportErrorMessage(error));
    } finally {
      setBusy(null);
    }
  };

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (!editing) return;
    const problem = draftProblem(draft);
    if (problem) {
      setFormError(problem);
      return;
    }
    const key = editingKey(editing) ?? "form";
    if (editing.kind === "proposal") {
      void run(key, async () => { await confirmMeetingTaskProposal(projectId, recordingId, editing.proposal.sourceNodeId, draft); }, "ยืนยันงานแล้ว");
    } else if (editing.kind === "task") {
      void run(key, async () => { await updateMeetingTask(projectId, editing.task.id, editing.task.revision, draft); }, "บันทึกการแก้ไขแล้ว");
    } else {
      void run(key, async () => { await createMeetingTask(projectId, recordingId, draft); }, "เพิ่มงานแล้ว");
    }
  };

  const confirmAll = () => {
    const visible = [...proposals];
    void run("all", async () => {
      for (const proposal of visible) {
        await confirmMeetingTaskProposal(projectId, recordingId, proposal.sourceNodeId, draftFromProposal(proposal));
      }
    }, `ยืนยัน ${visible.length.toLocaleString("th-TH")} งานแล้ว`);
    setConfirmAllPending(false);
  };

  const form = (hint: string | null) => (
    <form className="meeting-tasks__form" onSubmit={submit} aria-label="รายละเอียดงาน">
      {hint ? <p className="meeting-tasks__hint">AI คาดว่าผู้รับผิดชอบคือ “{hint}” — เลือกหรือพิมพ์เองด้านล่าง</p> : null}
      <label>
        <span>ชื่องาน</span>
        <input value={draft.title} maxLength={200} required onChange={(event) => setDraft({ ...draft, title: event.target.value })} />
      </label>
      <label>
        <span>รายละเอียด (ไม่บังคับ)</span>
        <textarea value={draft.description} maxLength={2000} rows={3} onChange={(event) => setDraft({ ...draft, description: event.target.value })} />
      </label>
      <div className="meeting-tasks__form-row">
        <label>
          <span>ผู้รับผิดชอบ</span>
          <input value={draft.assigneeLabel} maxLength={120} list={suggestionsId} placeholder="ยังไม่ระบุ" onChange={(event) => setDraft({ ...draft, assigneeLabel: event.target.value })} />
          <datalist id={suggestionsId}>
            {suggestions.map((name) => <option key={name} value={name} />)}
          </datalist>
        </label>
        <label>
          <span>กำหนดส่ง</span>
          <input type="date" value={draft.dueDate} onChange={(event) => setDraft({ ...draft, dueDate: event.target.value })} />
        </label>
        <label>
          <span>ความสำคัญ</span>
          <select value={draft.priority} onChange={(event) => setDraft({ ...draft, priority: event.target.value as MeetingTaskDraft["priority"] })}>
            {PRIORITY_OPTIONS.map((option) => <option key={option.value} value={option.value}>{option.label}</option>)}
          </select>
        </label>
      </div>
      {formError ? <p className="meeting-tasks__error" role="alert">{formError}</p> : null}
      <div className="meeting-tasks__form-actions">
        <button type="submit" className="meeting-tasks__primary" disabled={busy !== null}>
          <Check size={14} aria-hidden="true" />
          {editing?.kind === "proposal" ? "ยืนยันเป็นงาน" : editing?.kind === "task" ? "บันทึก" : "เพิ่มงาน"}
        </button>
        <button type="button" onClick={() => setEditing(null)} disabled={busy !== null}>ยกเลิก</button>
      </div>
    </form>
  );

  return (
    <section className="meeting-tasks" aria-labelledby={`${formId}-heading`} aria-busy={load.status === "loading"}>
      <div className="meeting-tasks__header">
        <h3 id={`${formId}-heading`}>งานจากการประชุม</h3>
        <button type="button" onClick={() => startEditing({ kind: "new" })} disabled={busy !== null}>
          <Plus size={14} aria-hidden="true" /> เพิ่มงานเอง
        </button>
      </div>
      <p className="meeting-tasks__note">ข้อเสนอจาก AI ยังไม่ใช่งาน จนกว่าคุณจะตรวจและยืนยัน ทุกอย่างเก็บในเครื่องนี้</p>
      <p className="meeting-tasks__status" role="status" aria-live="polite">{notice}</p>
      {load.status === "error" ? <p className="meeting-tasks__error" role="alert">{load.error}</p> : null}
      {load.status === "loading" && !data ? <p className="meeting-tasks__empty">กำลังอ่านงานจากการประชุม</p> : null}
      {currentKey === "new" ? form(null) : null}

      <h4 className="meeting-tasks__group">
        <span className="meeting-tasks__badge">AI เสนอ</span> รอตรวจ {proposals.length.toLocaleString("th-TH")} รายการ
      </h4>
      {data && proposals.length === 0 ? <p className="meeting-tasks__empty">ไม่มีข้อเสนอที่รอตรวจ</p> : null}
      {proposals.length > 1 ? (
        confirmAllPending ? (
          <div className="meeting-tasks__confirm-all" role="group" aria-label="ยืนยันทั้งหมด">
            <span>ยืนยันทั้ง {proposals.length.toLocaleString("th-TH")} รายการตามที่แสดง โดยยังไม่ระบุผู้รับผิดชอบ?</span>
            <button type="button" className="meeting-tasks__primary" onClick={confirmAll} disabled={busy !== null}>ยืนยันทั้งหมด</button>
            <button type="button" onClick={() => setConfirmAllPending(false)}>ไม่ใช่ตอนนี้</button>
          </div>
        ) : (
          <button type="button" className="meeting-tasks__link" onClick={() => setConfirmAllPending(true)} disabled={busy !== null}>
            ยืนยันทั้งหมดที่เห็น
          </button>
        )
      ) : null}
      <ul className="meeting-tasks__list">
        {proposals.map((proposal) => {
          const key = `proposal:${proposal.sourceNodeId}`;
          return (
            <li key={key} className="meeting-tasks__item meeting-tasks__item--proposal">
              {currentKey === key ? form(proposal.ownerHint) : (
                <>
                  <div className="meeting-tasks__item-main">
                    <strong>{proposal.title}</strong>
                    <span>
                      {proposal.ownerHint ? `AI คาดว่า: ${proposal.ownerHint}` : "AI ไม่ได้ระบุผู้รับผิดชอบ"}
                      {` · หลักฐาน ${proposal.evidenceSegmentIds.length.toLocaleString("th-TH")} ช่วงเสียง`}
                    </span>
                  </div>
                  <div className="meeting-tasks__item-actions">
                    <button type="button" className="meeting-tasks__primary" onClick={() => startEditing({ kind: "proposal", proposal })} disabled={busy !== null} aria-label={`ตรวจและยืนยัน: ${proposal.title}`}>
                      <Check size={14} aria-hidden="true" /> ตรวจและยืนยัน
                    </button>
                    <button type="button" onClick={() => void run(key, () => rejectMeetingTaskProposal(projectId, recordingId, proposal.sourceNodeId), "ปฏิเสธข้อเสนอแล้ว")} disabled={busy !== null} aria-label={`ปฏิเสธ: ${proposal.title}`}>
                      <X size={14} aria-hidden="true" /> ปฏิเสธ
                    </button>
                  </div>
                </>
              )}
            </li>
          );
        })}
      </ul>

      <h4 className="meeting-tasks__group">ยืนยันแล้ว {tasks.length.toLocaleString("th-TH")} งาน</h4>
      {data && tasks.length === 0 ? <p className="meeting-tasks__empty">ยังไม่มีงานที่ยืนยัน</p> : null}
      <ul className="meeting-tasks__list">
        {tasks.map((task) => {
          const key = `task:${task.id}`;
          return (
            <li key={key} className="meeting-tasks__item">
              {currentKey === key ? form(null) : (
                <>
                  <div className="meeting-tasks__item-main">
                    <strong>{task.title}</strong>
                    <span>
                      {task.assigneeLabel ? `ผู้รับผิดชอบ ${task.assigneeLabel}` : "ยังไม่ระบุผู้รับผิดชอบ"}
                      {` · ${dueDateLabel(task.dueDate)} · ${priorityLabel(task.priority)}`}
                      {task.sourceNodeId ? ` · หลักฐาน ${task.evidenceSegmentIds.length.toLocaleString("th-TH")} ช่วงเสียง` : " · เพิ่มเอง"}
                    </span>
                    {dispatchOn ? (dispatchStatuses.get(task.id) ?? []).map((status) => (
                      <span key={status.targetKind} className="meeting-tasks__sent">
                        {dispatchStatusLabel(status)}
                        {status.status === "sent" && status.externalUrl && isTrackerKind(status.targetKind) ? (
                          <button
                            type="button"
                            className="meeting-tasks__link"
                            onClick={() => {
                              const kind = status.targetKind as TrackerKind;
                              void openTrackerTask(projectId, recordingId, task.id, kind).catch((error) => setNotice(trackerErrorMessage(error)));
                            }}
                            aria-label={`เปิดใน ${TRACKER_NAMES[status.targetKind]}: ${task.title}`}
                          >
                            <ExternalLink size={12} aria-hidden="true" /> เปิดดู
                          </button>
                        ) : null}
                      </span>
                    )) : null}
                    {task.description ? <p>{task.description}</p> : null}
                  </div>
                  <div className="meeting-tasks__item-actions">
                    <button type="button" onClick={() => startEditing({ kind: "task", task })} disabled={busy !== null} aria-label={`แก้ไข: ${task.title}`}>
                      <Pencil size={14} aria-hidden="true" /> แก้ไข
                    </button>
                    <button type="button" onClick={() => void run(key, async () => { await cancelMeetingTask(projectId, task.id, task.revision); }, "ยกเลิกงานแล้ว")} disabled={busy !== null} aria-label={`ยกเลิกงาน: ${task.title}`}>
                      <Trash2 size={14} aria-hidden="true" /> ยกเลิกงาน
                    </button>
                  </div>
                </>
              )}
            </li>
          );
        })}
      </ul>

      <div className="meeting-tasks__export" role="group" aria-label="ส่งออกงาน">
        <h4 className="meeting-tasks__group"><Download size={14} aria-hidden="true" /> ส่งออกงาน</h4>
        <p className="meeting-tasks__hint">ไฟล์มีเฉพาะงานที่ยืนยันแล้ว ข้อเสนอ AI ที่ยังไม่ตรวจจะไม่อยู่ในไฟล์</p>
        <div className="meeting-tasks__item-actions">
          {TASK_EXPORT_OPTIONS.map((option) => (
            <button
              key={option.format}
              type="button"
              onClick={() => void exportTasks(option.format)}
              disabled={busy !== null || !data || (option.format === "csv" && tasks.length === 0)}
              title={option.hint}
            >
              {option.label}
            </button>
          ))}
        </div>
      </div>

      {dispatchOn ? (
        <TaskDispatchSection
          projectId={projectId}
          recordingId={recordingId}
          confirmedCount={tasks.length}
          onChanged={() => void reloadDispatch()}
        />
      ) : null}
      {dispatchOn ? trackers.map((kind) => (
        <TrackerDispatchSection
          key={kind}
          projectId={projectId}
          recordingId={recordingId}
          kind={kind}
          confirmedCount={tasks.length}
          taskTitles={new Map(tasks.map((task) => [task.id, task.title]))}
          onChanged={() => void reloadDispatch()}
        />
      )) : null}
    </section>
  );
}
