// Spec: docs/specs/2026-12-08-asr-model-download-spec.md (candidate; no requirement id assigned yet)
/**
 * Presentation helpers for the speech-model download card. Kept free of
 * `tauri.ts` and React so they can be tested directly.
 */

export type AsrModelState = "notInstalled" | "ready" | "unpinned";

export type AsrModelProgress = {
  doneBytes: number;
  totalBytes: number;
  doneFiles: number;
  totalFiles: number;
};

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "—";
  if (bytes >= 1_073_741_824) return (bytes / 1_073_741_824).toFixed(1) + " GB";
  return Math.max(1, Math.round(bytes / 1_048_576)) + " MB";
}

/** 0 to 100; never above 100 and never NaN, so a bar cannot overflow. */
export function progressPercent(progress: AsrModelProgress | null): number {
  if (!progress || !(progress.totalBytes > 0)) return 0;
  return Math.min(100, Math.max(0, Math.floor((progress.doneBytes / progress.totalBytes) * 100)));
}

export function describeModelState(state: AsrModelState, downloading: boolean): string {
  if (downloading) return "กำลังดาวน์โหลด";
  if (state === "ready") return "ติดตั้งแล้ว";
  if (state === "unpinned") return "ยังไม่พร้อมให้ดาวน์โหลดในแอป";
  return "ยังไม่ได้ติดตั้ง";
}

/**
 * The Download button is offered only for a pinned model that is not installed
 * and idle. A model that ships with the installer is already usable, so it is
 * not offered a second copy.
 */
export function canDownload(state: AsrModelState, anyDownloading: boolean, bundled = false): boolean {
  return state === "notInstalled" && !anyDownloading && !bundled;
}

export type AsrModelAvailability = { id: string; state: AsrModelState; bundled: boolean };

const SETTINGS_PATH = "ตั้งค่า > ระบบและประสิทธิภาพ > โมเดลถอดเสียง";

function modelAvailable(models: AsrModelAvailability[], id: string): boolean {
  const model = models.find((entry) => entry.id === id);
  return model !== undefined && (model.state === "ready" || model.bundled);
}

/**
 * One line to show on the live setup tab when the model the chosen language
 * needs is missing, or `null` when nothing is wrong or the status is unknown.
 * Thai uses OpenThai Edge when present and falls back to Whisper turbo.
 */
export function liveModelNotice(models: AsrModelAvailability[] | null, language: string): string | null {
  if (!models) return null;
  const turbo = modelAvailable(models, "large-v3-turbo");
  if (language === "th") {
    if (modelAvailable(models, "openthai-edge")) return null;
    return turbo
      ? `ยังไม่มีโมเดล OpenThai Edge ประชุมภาษาไทยจะใช้ Whisper ซึ่งช้ากว่า ดาวน์โหลดได้ที่ ${SETTINGS_PATH}`
      : `ยังไม่มีโมเดลถอดเสียงสำหรับภาษาไทย ดาวน์โหลด OpenThai Edge ได้ที่ ${SETTINGS_PATH}`;
  }
  if (turbo) {
    // Slim install: only Whisper turbo is present. Auto language may hear Thai,
    // where OpenThai Edge is the better model, so suggest it.
    return language === "auto" && !modelAvailable(models, "openthai-edge")
      ? `ถ้าประชุมภาษาไทย แนะนำให้ดาวน์โหลดโมเดล OpenThai Edge เพื่อถอดเสียงไทยได้เร็วและแม่นกว่า ดาวน์โหลดได้ที่ ${SETTINGS_PATH}`
      : null;
  }
  return `ยังไม่มีโมเดล Whisper ดาวน์โหลดได้ที่ ${SETTINGS_PATH}`;
}
