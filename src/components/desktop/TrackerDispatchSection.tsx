// @req FR-122, FR-123
// @spec docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md §6.1, §7, §8
// @tested tests/taskTrackers.test.mjs
//
// Send confirmed tasks to Trello or Notion: set the destination up once
// (credentials, then "ทดสอบการเชื่อมต่อ" to pick the list or properties),
// then a local preview of every field that leaves the machine, then one
// approval that sends one card or page per task.

import { PlugZap, Send, Settings2, ShieldCheck } from "lucide-react";
import { useCallback, useEffect, useState, type FormEvent } from "react";
import {
  deleteTrackerDestination,
  getTrackerDestination,
  saveTrackerDestination,
  trackerDestinationOptions,
  trackerDispatchPreview,
  trackerDispatchSend,
} from "../../tauri.ts";
import {
  TRACKER_NAMES,
  trackerErrorMessage,
  trackerForm,
  trackerLabel,
  trackerPreviewRows,
  trackerSendNotice,
  type TrackerDestination,
  type TrackerDestinationForm,
  type TrackerKind,
  type TrackerOptions,
  type TrackerPreview,
} from "../../lib/taskTrackers.ts";

type TrackerDispatchSectionProps = {
  projectId: string;
  recordingId: string;
  kind: TrackerKind;
  confirmedCount: number;
  taskTitles: Map<string, string>;
  onChanged: () => void;
};

export function TrackerDispatchSection({ projectId, recordingId, kind, confirmedCount, taskTitles, onChanged }: TrackerDispatchSectionProps) {
  const name = TRACKER_NAMES[kind];
  const [destination, setDestination] = useState<TrackerDestination | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [editing, setEditing] = useState(false);
  const [form, setForm] = useState<TrackerDestinationForm>(trackerForm(null));
  const [options, setOptions] = useState<TrackerOptions | null>(null);
  const [preview, setPreview] = useState<TrackerPreview | null>(null);
  const [retryIds, setRetryIds] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [error, setError] = useState<string | null>(null);

  const loadDestination = useCallback(async () => {
    try {
      const value = await getTrackerDestination(projectId, kind);
      setDestination(value);
      setForm(trackerForm(value));
    } catch (failure) {
      setError(trackerErrorMessage(failure));
    } finally {
      setLoaded(true);
    }
  }, [projectId, kind]);

  useEffect(() => {
    setPreview(null);
    setRetryIds([]);
    setOptions(null);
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
      setError(trackerErrorMessage(failure));
    } finally {
      setBusy(false);
    }
  };

  const saveCredentials = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    void act(async () => {
      const saved = await saveTrackerDestination(projectId, kind, form, destination?.label ?? null);
      setDestination(saved);
      setForm(trackerForm(saved));
      setEditing(false);
      setOptions(null);
      setMessage(saved.ready ? `บันทึกปลายทาง ${name} แล้ว` : `บันทึกแล้ว กด "ทดสอบการเชื่อมต่อ" เพื่อเลือกที่ลงงาน`);
    });
  };

  const testConnection = () => void act(async () => {
    const result = await trackerDestinationOptions(projectId, kind);
    setOptions(result);
    setForm((current) => {
      const choices = kind === "notion" ? result.dataSources : result.lists;
      const target = choices.some((item) => item.id === current.target) ? current.target : (choices[0]?.id ?? "");
      const source = result.dataSources.find((item) => item.id === target);
      return {
        ...current,
        target,
        dateProperty: source?.dateProperties.includes(current.dateProperty) ? current.dateProperty : "",
      };
    });
    setMessage(`เชื่อมต่อ ${name} ได้${result.containerName ? ` · ${result.containerName}` : ""}`);
  });

  const saveTarget = () => void act(async () => {
    const saved = await saveTrackerDestination(projectId, kind, { ...form, apiKey: "", token: "" }, trackerLabel(kind, options, form.target));
    setDestination(saved);
    setForm(trackerForm(saved));
    setOptions(null);
    setMessage(`บันทึกที่ลงงานใน ${name} แล้ว`);
  });

  const removeSettings = () => void act(async () => {
    await deleteTrackerDestination(projectId, kind);
    setDestination(null);
    setForm(trackerForm(null));
    setEditing(false);
    setOptions(null);
    setPreview(null);
    setMessage(`ลบปลายทาง ${name} และ token ออกจากเครื่องแล้ว`);
  });

  const openPreview = (retry: string[]) => void act(async () => {
    setRetryIds(retry);
    setPreview(await trackerDispatchPreview(projectId, recordingId, kind, retry));
  });

  const toggleRetry = (taskId: string) => {
    const next = retryIds.includes(taskId) ? retryIds.filter((id) => id !== taskId) : [...retryIds, taskId];
    openPreview(next);
  };

  const send = (current: TrackerPreview) => void act(async () => {
    const outcome = await trackerDispatchSend(projectId, recordingId, kind, current.previewHash, retryIds);
    setPreview(null);
    setRetryIds([]);
    const notice = trackerSendNotice(kind, outcome);
    if (outcome.failed > 0 || outcome.unknown > 0) setError(notice);
    else setMessage(notice);
    onChanged();
  });

  if (!loaded) return null;

  const credentialsForm = (
    <form className="meeting-tasks__form" onSubmit={saveCredentials} aria-label={`ตั้งค่าปลายทาง ${name}`}>
      <label>
        <span>{kind === "trello" ? "ลิงก์บอร์ด Trello" : "ลิงก์ database ของ Notion"}</span>
        <input
          value={form.container}
          required
          inputMode="url"
          placeholder={kind === "trello" ? "https://trello.com/b/…" : "https://app.notion.com/…"}
          onChange={(event) => setForm({ ...form, container: event.target.value })}
        />
      </label>
      {kind === "trello" ? (
        <label>
          <span>{destination?.hasCredentials ? "API key ใหม่ (เว้นว่างเพื่อใช้ค่าเดิม)" : "API key ของ Trello"}</span>
          <input type="password" autoComplete="off" value={form.apiKey} required={!destination?.hasCredentials} onChange={(event) => setForm({ ...form, apiKey: event.target.value })} />
        </label>
      ) : null}
      <label>
        <span>{destination?.hasCredentials ? "token ใหม่ (เว้นว่างเพื่อใช้ค่าเดิม)" : kind === "trello" ? "token ของ Trello" : "integration token ของ Notion"}</span>
        <input type="password" autoComplete="off" value={form.token} required={!destination?.hasCredentials} onChange={(event) => setForm({ ...form, token: event.target.value })} />
      </label>
      <p className="meeting-tasks__hint">
        {kind === "notion"
          ? "สร้าง internal integration ใน Notion แล้วเชิญเข้า database นี้ (Connections) ก่อน "
          : "สร้าง API key และ token ที่ trello.com/power-ups/admin "}
        token เก็บในที่เก็บรหัสของ Windows เท่านั้น และใช้ได้กับ {kind === "trello" ? "api.trello.com" : "api.notion.com"} เท่านั้น
      </p>
      <div className="meeting-tasks__form-actions">
        <button type="submit" className="meeting-tasks__primary" disabled={busy}>บันทึก</button>
        <button type="button" onClick={() => { setEditing(false); setForm(trackerForm(destination)); }} disabled={busy}>ยกเลิก</button>
        {destination ? <button type="button" onClick={removeSettings} disabled={busy}>ลบปลายทาง</button> : null}
      </div>
    </form>
  );

  const notionSource = options?.dataSources.find((source) => source.id === form.target) ?? null;
  const targetPicker = options ? (
    <div className="meeting-tasks__form" role="group" aria-label={`เลือกที่ลงงานใน ${name}`}>
      {kind === "trello" ? (
        <label>
          <span>ลิสต์ที่จะสร้างการ์ด</span>
          <select value={form.target} onChange={(event) => setForm({ ...form, target: event.target.value })}>
            {options.lists.map((list) => <option key={list.id} value={list.id}>{list.name}</option>)}
          </select>
        </label>
      ) : (
        <>
          {options.dataSources.length > 1 ? (
            <label>
              <span>แหล่งข้อมูลใน database ที่จะสร้างหน้า</span>
              <select value={form.target} onChange={(event) => setForm({ ...form, target: event.target.value, dateProperty: "" })}>
                {options.dataSources.map((source) => <option key={source.id} value={source.id}>{source.name}</option>)}
              </select>
            </label>
          ) : null}
          <p className="meeting-tasks__note">ชื่องานลงใน property หัวเรื่อง: <strong>{notionSource?.titleProperty ?? "ไม่พบ"}</strong></p>
          <label>
            <span>property วันที่สำหรับกำหนดส่ง (ไม่บังคับ)</span>
            <select value={form.dateProperty} onChange={(event) => setForm({ ...form, dateProperty: event.target.value })}>
              <option value="">ไม่ใส่ (เขียนไว้ในเนื้อหาหน้า)</option>
              {(notionSource?.dateProperties ?? []).map((property) => <option key={property} value={property}>{property}</option>)}
            </select>
          </label>
        </>
      )}
      <div className="meeting-tasks__form-actions">
        <button type="button" className="meeting-tasks__primary" onClick={saveTarget} disabled={busy || !form.target}>บันทึกที่ลงงาน</button>
        <button type="button" onClick={() => setOptions(null)} disabled={busy}>ยกเลิก</button>
      </div>
    </div>
  ) : null;

  return (
    <section className="meeting-tasks__dispatch" aria-label={`ส่งงานไป ${name}`}>
      <h4 className="meeting-tasks__group"><Send size={14} aria-hidden="true" /> ส่งไป {name}</h4>
      <p className="meeting-tasks__status" role="status" aria-live="polite">{message}</p>
      {error ? <p className="meeting-tasks__error" role="alert">{error}</p> : null}

      {!destination && !editing ? (
        <div className="meeting-tasks__item-actions">
          <span className="meeting-tasks__note">ยังไม่ได้ตั้งค่าปลายทาง {name} ของโปรเจกต์นี้</span>
          <button type="button" onClick={() => setEditing(true)}><Settings2 size={14} aria-hidden="true" /> ตั้งค่า</button>
        </div>
      ) : null}
      {editing ? credentialsForm : null}

      {destination && !editing ? (
        <>
          <p className="meeting-tasks__note">
            ปลายทาง {destination.label} · {destination.host}
            {destination.ready ? "" : " · ยังไม่ได้เลือกที่ลงงาน"}
          </p>
          <div className="meeting-tasks__item-actions">
            <button type="button" onClick={() => setEditing(true)} disabled={busy}><Settings2 size={14} aria-hidden="true" /> แก้การตั้งค่า</button>
            <button type="button" onClick={testConnection} disabled={busy}><PlugZap size={14} aria-hidden="true" /> ทดสอบการเชื่อมต่อ</button>
            {destination.ready && !preview ? (
              <button type="button" className="meeting-tasks__primary" onClick={() => openPreview([])} disabled={busy || confirmedCount === 0}>
                ดูข้อมูลที่จะส่ง
              </button>
            ) : null}
          </div>
          {targetPicker}
        </>
      ) : null}

      {preview ? (
        <div className="meeting-tasks__preview">
          <p className="meeting-tasks__hint"><ShieldCheck size={14} aria-hidden="true" /> ข้อมูลด้านล่างคือทั้งหมดที่จะออกจากเครื่องไปที่ {preview.destination.host} ({preview.method} {preview.endpoint}) ไม่มี transcript หรือไฟล์เสียง</p>
          <table>
            <caption>
              จะสร้าง {preview.items.length.toLocaleString("th-TH")} งาน ทีละงาน
              {preview.alreadySentTaskIds.length > 0 ? ` · ข้าม ${preview.alreadySentTaskIds.length.toLocaleString("th-TH")} งานที่ส่งแล้ว` : ""}
              {preview.deferredTaskIds.length > 0 ? ` · อีก ${preview.deferredTaskIds.length.toLocaleString("th-TH")} งานส่งรอบถัดไป (ครั้งละไม่เกิน 20)` : ""}
            </caption>
            <thead><tr><th scope="col">งาน</th><th scope="col">ผู้รับผิดชอบ</th><th scope="col">กำหนดส่ง</th><th scope="col">ความสำคัญ</th><th scope="col">รหัสอ้างอิง</th></tr></thead>
            <tbody>
              {trackerPreviewRows(preview).map((row, index) => (
                <tr key={preview.items[index]?.taskId ?? index}><td>{row.title}</td><td>{row.assignee}</td><td>{row.due}</td><td>{row.priority}</td><td><code>{row.reference}</code></td></tr>
              ))}
            </tbody>
          </table>
          <details>
            <summary>ดูข้อมูลดิบที่จะส่ง (JSON)</summary>
            <pre className="meeting-tasks__json">{JSON.stringify(preview.items.map((item) => item.body), null, 2)}</pre>
          </details>
          {preview.unknownTaskIds.length > 0 || retryIds.length > 0 ? (
            <fieldset className="meeting-tasks__check">
              <legend>ไม่แน่ใจว่าส่งถึง {name} ไหม — ค้นรหัสอ้างอิงใน {name} ก่อน ถ้ายังไม่มีจึงเลือกส่งอีกครั้ง</legend>
              {[...preview.unknownTaskIds, ...retryIds.filter((id) => !preview.unknownTaskIds.includes(id))].map((taskId) => (
                <label key={taskId}>
                  <input type="checkbox" checked={retryIds.includes(taskId)} onChange={() => toggleRetry(taskId)} disabled={busy} />
                  {" "}{taskTitles.get(taskId) ?? taskId} — ตรวจแล้วว่ายังไม่มี ส่งอีกครั้ง
                </label>
              ))}
            </fieldset>
          ) : null}
          <div className="meeting-tasks__form-actions">
            <button type="button" className="meeting-tasks__primary" onClick={() => send(preview)} disabled={busy || preview.items.length === 0}>
              ส่งไป {name} {preview.items.length.toLocaleString("th-TH")} งาน
            </button>
            <button type="button" onClick={() => { setPreview(null); setRetryIds([]); }} disabled={busy}>ยกเลิก</button>
          </div>
        </div>
      ) : null}
    </section>
  );
}
