// @req FR-121, FR-123
// @spec docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md §6.2, §8
// @tested tests/taskDispatch.test.mjs
//
// Send confirmed tasks to Zuri in three explicit steps: a local preview of
// every field that leaves the machine, Zuri's dry-run, then the commit.

import { Send, Settings2, ShieldCheck } from "lucide-react";
import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  deleteTaskDestination,
  getTaskDestination,
  saveTaskDestination,
  taskDispatchCommit,
  taskDispatchDryRun,
  taskDispatchPreview,
} from "../../tauri.ts";
import {
  destinationForm,
  dispatchErrorMessage,
  previewRows,
  type DispatchPreview,
  type DryRunOutcome,
  type TaskDestination,
  type TaskDestinationForm,
} from "../../lib/taskDispatch.ts";

type Step =
  | { kind: "idle" }
  | { kind: "preview"; preview: DispatchPreview }
  | { kind: "checked"; preview: DispatchPreview; outcome: DryRunOutcome };

type TaskDispatchSectionProps = {
  projectId: string;
  recordingId: string;
  confirmedCount: number;
  onChanged: () => void;
};

export function TaskDispatchSection({ projectId, recordingId, confirmedCount, onChanged }: TaskDispatchSectionProps) {
  const [destination, setDestination] = useState<TaskDestination | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [editing, setEditing] = useState(false);
  const [form, setForm] = useState<TaskDestinationForm>(destinationForm(null));
  const [step, setStep] = useState<Step>({ kind: "idle" });
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState<string | null>(null);

  const loadDestination = useCallback(async () => {
    try {
      const value = await getTaskDestination(projectId);
      setDestination(value);
      setForm(destinationForm(value));
    } catch (failure) {
      setError(dispatchErrorMessage(failure));
    } finally {
      setLoaded(true);
    }
  }, [projectId]);

  useEffect(() => {
    setStep({ kind: "idle" });
    setMessage("");
    setError(null);
    void loadDestination();
  }, [loadDestination, recordingId]);

  const act = async (action: () => Promise<void>) => {
    setBusy(true);
    setError(null);
    setMessage("");
    try {
      await action();
    } catch (failure) {
      setError(dispatchErrorMessage(failure));
    } finally {
      setBusy(false);
    }
  };

  const saveSettings = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    void act(async () => {
      const saved = await saveTaskDestination(projectId, form);
      setDestination(saved);
      setForm(destinationForm(saved));
      setEditing(false);
      setMessage("บันทึกปลายทาง Zuri แล้ว");
    });
  };

  const removeSettings = () => void act(async () => {
    await deleteTaskDestination(projectId);
    setDestination(null);
    setForm(destinationForm(null));
    setEditing(false);
    setStep({ kind: "idle" });
    setMessage("ลบปลายทางและ API key ออกจากเครื่องแล้ว");
  });

  const openPreview = () => void act(async () => {
    setStep({ kind: "preview", preview: await taskDispatchPreview(projectId, recordingId) });
  });

  const checkWithZuri = (preview: DispatchPreview) => void act(async () => {
    const outcome = await taskDispatchDryRun(projectId, recordingId, preview.previewHash);
    setStep({ kind: "checked", preview, outcome });
    onChanged();
  });

  const send = (preview: DispatchPreview) => void act(async () => {
    const outcome = await taskDispatchCommit(projectId, recordingId, preview.previewHash);
    if (outcome.committed) {
      setStep({ kind: "idle" });
      setMessage(outcome.replay
        ? `Zuri มีงานชุดนี้อยู่แล้ว ไม่ได้สร้างซ้ำ (${outcome.taskCount.toLocaleString("th-TH")} งาน)`
        : `ส่งเข้า Zuri แล้ว ${outcome.taskCount.toLocaleString("th-TH")} งาน`);
    } else {
      setError(outcome.errors[0] ?? "Zuri ไม่รับงานชุดนี้");
    }
    onChanged();
  });

  if (!loaded) return null;

  const settingsForm = (
    <form className="meeting-tasks__form" onSubmit={saveSettings} aria-label="ตั้งค่าปลายทาง Zuri">
      <label>
        <span>ที่อยู่ Zuri (https://)</span>
        <input value={form.baseUrl} required inputMode="url" placeholder="https://zuri.example.com" onChange={(event) => setForm({ ...form, baseUrl: event.target.value })} />
      </label>
      <div className="meeting-tasks__form-row">
        <label>
          <span>รหัส workspace</span>
          <input value={form.workspaceCode} required onChange={(event) => setForm({ ...form, workspaceCode: event.target.value })} />
        </label>
        <label>
          <span>รหัส project (ไม่บังคับ)</span>
          <input value={form.projectCode} onChange={(event) => setForm({ ...form, projectCode: event.target.value })} />
        </label>
        <label>
          <span>รหัส workstream (ไม่บังคับ)</span>
          <input value={form.workstreamCode} onChange={(event) => setForm({ ...form, workstreamCode: event.target.value })} />
        </label>
      </div>
      <label>
        <span>{destination?.hasToken ? "API key ใหม่ (เว้นว่างเพื่อใช้ key เดิม)" : "API key ของ Zuri"}</span>
        <input type="password" autoComplete="off" value={form.token} required={!destination?.hasToken} onChange={(event) => setForm({ ...form, token: event.target.value })} />
      </label>
      <p className="meeting-tasks__hint">API key เก็บในที่เก็บรหัสของ Windows เท่านั้น และใช้ได้กับ Zuri ที่อยู่ด้านบนเท่านั้น แนะนำให้สร้าง key แยกสำหรับ FUNG</p>
      <div className="meeting-tasks__form-actions">
        <button type="submit" className="meeting-tasks__primary" disabled={busy}>บันทึก</button>
        <button type="button" onClick={() => { setEditing(false); setForm(destinationForm(destination)); }} disabled={busy}>ยกเลิก</button>
        {destination ? <button type="button" onClick={removeSettings} disabled={busy}>ลบปลายทาง</button> : null}
      </div>
    </form>
  );

  return (
    <section className="meeting-tasks__dispatch" aria-label="ส่งงานเข้า Zuri">
      <h4 className="meeting-tasks__group"><Send size={14} aria-hidden="true" /> ส่งเข้า Zuri Mission Control</h4>
      <p className="meeting-tasks__status" role="status" aria-live="polite">{message}</p>
      {error ? <p className="meeting-tasks__error" role="alert">{error}</p> : null}

      {!destination && !editing ? (
        <div className="meeting-tasks__item-actions">
          <span className="meeting-tasks__note">ยังไม่ได้ตั้งค่าปลายทาง Zuri ของโปรเจกต์นี้</span>
          <button type="button" onClick={() => setEditing(true)}><Settings2 size={14} aria-hidden="true" /> ตั้งค่า</button>
        </div>
      ) : null}
      {editing ? settingsForm : null}

      {destination && !editing ? (
        <>
          <p className="meeting-tasks__note">
            ปลายทาง {destination.host} · workspace {destination.workspaceCode}
            {destination.projectCode ? ` · project ${destination.projectCode}` : ""}
            {` · id ผู้ใช้ FUNG สำหรับผูกใน Zuri: `}<code>{destination.sourceUserId}</code>
          </p>
          <div className="meeting-tasks__item-actions">
            <button type="button" onClick={() => setEditing(true)} disabled={busy}><Settings2 size={14} aria-hidden="true" /> แก้การตั้งค่า</button>
            {step.kind === "idle" ? (
              <button type="button" className="meeting-tasks__primary" onClick={openPreview} disabled={busy || confirmedCount === 0}>
                ดูข้อมูลที่จะส่ง
              </button>
            ) : null}
          </div>
        </>
      ) : null}

      {step.kind !== "idle" ? (
        <div className="meeting-tasks__preview">
          <p className="meeting-tasks__hint"><ShieldCheck size={14} aria-hidden="true" /> ข้อมูลด้านล่างคือทั้งหมดที่จะออกจากเครื่องไปที่ {step.preview.destination.host} ไม่มี transcript หรือไฟล์เสียง</p>
          <table>
            <caption>งานที่จะส่ง {step.preview.taskIds.length.toLocaleString("th-TH")} งาน{step.preview.alreadySentTaskIds.length > 0 ? ` (ข้าม ${step.preview.alreadySentTaskIds.length.toLocaleString("th-TH")} งานที่ส่งแล้ว)` : ""}</caption>
            <thead><tr><th scope="col">งาน</th><th scope="col">ผู้รับผิดชอบ</th><th scope="col">กำหนดส่ง</th><th scope="col">หลักฐาน</th></tr></thead>
            <tbody>
              {previewRows(step.preview).map((row, index) => (
                <tr key={step.preview.taskIds[index] ?? index}><td>{row.title}</td><td>{row.assignee}</td><td>{row.due}</td><td>{row.evidence}</td></tr>
              ))}
            </tbody>
          </table>
          {step.kind === "checked" ? (
            <div className="meeting-tasks__check">
              {step.outcome.valid ? <p>Zuri ตรวจแล้ว รับได้ {step.outcome.taskCount.toLocaleString("th-TH")} งาน (ยังไม่บันทึกใน Zuri)</p> : <p className="meeting-tasks__error">Zuri ไม่รับงานชุดนี้</p>}
              {step.outcome.warnings.length > 0 ? (
                <ul>{step.outcome.warnings.map((warning, index) => <li key={`${warning.code}-${index}`}>{warning.message || warning.code}</li>)}</ul>
              ) : null}
              {step.outcome.errors.length > 0 ? (
                <ul className="meeting-tasks__error">{step.outcome.errors.map((item, index) => <li key={index}>{item}</li>)}</ul>
              ) : null}
            </div>
          ) : null}
          <div className="meeting-tasks__form-actions">
            {step.kind === "preview" ? (
              <button type="button" className="meeting-tasks__primary" onClick={() => checkWithZuri(step.preview)} disabled={busy}>ตรวจกับ Zuri</button>
            ) : null}
            {step.kind === "checked" && step.outcome.valid ? (
              <button type="button" className="meeting-tasks__primary" onClick={() => send(step.preview)} disabled={busy}>ส่งเข้า Zuri</button>
            ) : null}
            <button type="button" onClick={() => setStep({ kind: "idle" })} disabled={busy}>ยกเลิก</button>
          </div>
        </div>
      ) : null}
    </section>
  );
}
