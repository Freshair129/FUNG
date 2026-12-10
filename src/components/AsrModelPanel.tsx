// Spec: docs/specs/2026-12-08-asr-model-download-spec.md (candidate; no requirement id assigned yet)
import { useCallback, useEffect, useState } from "react";
import {
  asrModelCancel,
  asrModelDownload,
  asrModelRemove,
  asrModelsStatus,
  onAsrModelFinished,
  onAsrModelProgress,
  type AsrModelProgressEvent,
  type AsrModelsOverview,
  type AsrModelStatus,
} from "../tauri";
import { canDownload, describeModelState, formatBytes, progressPercent } from "../lib/asrModels";
import "./AsrModelPanel.css";

/**
 * Per-model licence reminder shown in the confirmation. DRAFT wording written by
 * an agent at the owner's request (2026-12-08); it is not approved until the
 * owner approves it (spec Q3). Facts come from the model's own licence page.
 */
const LICENCE_NOTES: Record<string, string> = {
  "openthai-edge":
    "OpenThai Edge ใช้ได้ฟรีสำหรับกลุ่มธุรกิจที่มีรายได้รวมไม่เกิน 10 ล้านดอลลาร์สหรัฐต่อปี " +
    "หากองค์กรของคุณใหญ่กว่านี้ ต้องซื้อ Enterprise License จากผู้พัฒนา (iApp, sale@iapp.co.th) ก่อนใช้งาน " +
    "ไฟล์ LICENSE และ NOTICE จะถูกเก็บไว้คู่กับโมเดล",
  "large-v3-turbo":
    "Whisper large-v3-turbo เป็นโมเดลของ OpenAI ภายใต้ใบอนุญาต MIT ไฟล์ที่ดาวน์โหลดเป็นการแปลงรูปแบบโดยบุคคลที่สาม",
};

/**
 * Speech-model downloads. Nothing is fetched until the user presses the button
 * and confirms; the confirmation lists what will be fetched and shows the
 * licence reminder above (draft, owner approval pending).
 */
export function AsrModelPanel() {
  const [overview, setOverview] = useState<AsrModelsOverview | null>(null);
  const [progress, setProgress] = useState<AsrModelProgressEvent | null>(null);
  const [confirmId, setConfirmId] = useState<string | null>(null);
  const [removeId, setRemoveId] = useState<string | null>(null);
  const [error, setError] = useState<{ id: string | null; message: string } | null>(null);

  const refresh = useCallback(async () => {
    try {
      setOverview(await asrModelsStatus());
    } catch (err) {
      setError({ id: null, message: String(err) });
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  useEffect(() => {
    let disposed = false;
    const disposers: Array<() => void> = [];
    void (async () => {
      const offProgress = await onAsrModelProgress(setProgress);
      const offFinished = await onAsrModelFinished((finished) => {
        setProgress(null);
        if (!finished.ok && finished.code !== "cancelled") {
          setError({ id: finished.id, message: finished.detail ?? finished.code ?? "ดาวน์โหลดไม่สำเร็จ" });
        }
        void refresh();
      });
      if (disposed) {
        offProgress();
        offFinished();
      } else {
        disposers.push(offProgress, offFinished);
      }
    })();
    return () => {
      disposed = true;
      for (const dispose of disposers) dispose();
    };
  }, [refresh]);

  if (!overview) {
    return (
      <section className="asr-models" aria-label="โมเดลถอดเสียง">
        <p className="asr-models__note">กำลังตรวจสอบโมเดล…</p>
      </section>
    );
  }
  const anyDownloading = overview.downloading !== null;

  const start = async (id: string) => {
    setError(null);
    setConfirmId(null);
    try {
      await asrModelDownload(id);
      await refresh();
    } catch (err) {
      setError({ id, message: String(err) });
    }
  };

  const remove = async (id: string) => {
    setError(null);
    setRemoveId(null);
    try {
      await asrModelRemove(id);
      await refresh();
    } catch (err) {
      setError({ id, message: String(err) });
    }
  };

  const row = (model: AsrModelStatus) => {
    const downloading = overview.downloading === model.id;
    return (
      <div className="asr-models__row" key={model.id}>
        <div className="asr-models__row-head">
          <strong>{model.displayName}</strong>
          <span className="asr-models__badge">{model.bundled && model.state === "notInstalled" && !downloading ? "มากับตัวติดตั้ง" : describeModelState(model.state, downloading)}</span>
        </div>
        <p className="asr-models__note">ใช้สำหรับ: {model.neededFor}</p>
        {model.state !== "unpinned" ? (
          <p className="asr-models__note">ขนาดดาวน์โหลด {formatBytes(model.totalBytes)} · ไฟล์ {model.fileNames.length} ไฟล์</p>
        ) : null}
        {downloading ? (
          <>
            <progress max={100} value={progressPercent(progress)} aria-label={"ความคืบหน้า " + model.displayName} />
            {progress ? (
              <p className="asr-models__note" role="status">
                {formatBytes(progress.doneBytes)} จาก {formatBytes(progress.totalBytes)} · ไฟล์ {progress.doneFiles}/{progress.totalFiles}
              </p>
            ) : null}
            <div className="asr-models__actions">
              <button type="button" onClick={() => void asrModelCancel()}>ยกเลิก</button>
            </div>
          </>
        ) : null}
        {error && error.id === model.id ? <p className="asr-models__error" role="alert">{error.message}</p> : null}
        {removeId === model.id ? (
          <div role="group" aria-label={"ยืนยันการลบ " + model.displayName}>
            <p className="asr-models__note">
              ลบ {model.displayName} ({formatBytes(model.totalBytes)}) ออกจากเครื่อง? ฟีเจอร์ที่ต้องใช้ ({model.neededFor}) จะใช้ไม่ได้จนกว่าจะดาวน์โหลดใหม่
            </p>
            <div className="asr-models__actions">
              <button type="button" className="asr-models__primary" onClick={() => void remove(model.id)}>ยืนยันลบ</button>
              <button type="button" onClick={() => setRemoveId(null)}>ไม่ลบ</button>
            </div>
          </div>
        ) : confirmId === model.id ? (
          <div role="group" aria-label={"ยืนยันการดาวน์โหลด " + model.displayName}>
            <p className="asr-models__note">
              จะดาวน์โหลด {model.fileNames.join(", ")} ({formatBytes(model.totalBytes)}) ครั้งเดียวจาก huggingface.co
              ข้อมูลการประชุมและเสียงของคุณไม่ถูกส่งออก ไฟล์จะถูกตรวจค่า SHA-256 และลบทิ้งถ้าไม่ตรง
              ใบอนุญาตของโมเดล: {model.licenceName}
            </p>
            {model.licenceUrl ? <p className="asr-models__note">หน้าใบอนุญาต: {model.licenceUrl}</p> : null}
            {LICENCE_NOTES[model.id] ? <p className="asr-models__note">{LICENCE_NOTES[model.id]}</p> : null}
            <p className="asr-models__note">การกดยืนยันหมายความว่าคุณรับทราบเงื่อนไขใบอนุญาตของโมเดลข้างต้น</p>
            <div className="asr-models__actions">
              <button type="button" className="asr-models__primary" onClick={() => void start(model.id)}>ยืนยันดาวน์โหลด</button>
              <button type="button" onClick={() => setConfirmId(null)}>ไม่ดาวน์โหลด</button>
            </div>
          </div>
        ) : (
          <div className="asr-models__actions">
            {canDownload(model.state, anyDownloading, model.bundled) ? (
              <button type="button" className="asr-models__primary" onClick={() => setConfirmId(model.id)}>ดาวน์โหลด</button>
            ) : null}
            {model.state === "ready" && !downloading ? (
              <button type="button" onClick={() => setRemoveId(model.id)}>ลบโมเดลที่ดาวน์โหลด</button>
            ) : null}
          </div>
        )}
      </div>
    );
  };

  return (
    <section className="asr-models" aria-label="โมเดลถอดเสียง">
      <h3>โมเดลถอดเสียง</h3>
      <p className="asr-models__lede">
        โมเดลที่ไม่ได้มาพร้อมตัวติดตั้งดาวน์โหลดได้จากที่นี่ แอปจะไม่ดาวน์โหลดเองโดยไม่ได้กดยืนยัน
      </p>
      {overview.models.map(row)}
      {error && error.id === null ? <p className="asr-models__error" role="alert">{error.message}</p> : null}
    </section>
  );
}
