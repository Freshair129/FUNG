// @req FR-120
// @spec docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md §5
// @tested tests/taskExport.test.mjs
//
// Export confirmed meeting tasks to a file. Rendering and writing happen in
// Rust; the webview only picks the format and shows the outcome.

export type TaskExportFormat = "csv" | "minutes_md";

export type TaskExportResult = {
  path: string;
  taskCount: number;
};

export const TASK_EXPORT_OPTIONS: ReadonlyArray<{ format: TaskExportFormat; label: string; hint: string }> = [
  { format: "minutes_md", label: "Minute of Note (.md)", hint: "สรุป มติ และตารางงานที่ยืนยันแล้ว" },
  { format: "csv", label: "ตารางงาน (.csv)", hint: "เปิดใน Excel ได้ ภาษาไทยไม่เพี้ยน" },
];

/** The file name only, so the notice does not print the whole local path. */
export function exportFileName(path: string): string {
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

export function taskExportNotice(result: TaskExportResult | null): string {
  if (!result) return "ยกเลิกการส่งออก";
  return `ส่งออกแล้ว ${result.taskCount.toLocaleString("th-TH")} งาน → ${exportFileName(result.path)}`;
}

export function taskExportErrorMessage(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error ?? "");
  if (text.includes("nothing_to_export")) return "ยังไม่มีงานที่ยืนยัน จึงยังส่งออกตารางงานไม่ได้";
  if (text.includes("export_wrong_extension")) return "นามสกุลไฟล์ไม่ตรงกับรูปแบบที่เลือก";
  if (text.includes("export_write_failed")) return "เขียนไฟล์ไม่สำเร็จ ลองเลือกที่เก็บอื่น";
  if (text.includes("not found")) return "ไม่พบบันทึกนี้แล้ว";
  return "ส่งออกไม่สำเร็จ ลองอีกครั้ง";
}
