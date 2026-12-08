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

/** The Download button is offered only for a pinned model that is not installed and idle. */
export function canDownload(state: AsrModelState, anyDownloading: boolean): boolean {
  return state === "notInstalled" && !anyDownloading;
}
