// Mirrors `src-tauri/src/summary_templates.rs`; the Rust side validates.
export const SUMMARY_TEMPLATES = [
  { id: "general", label: "ทั่วไป" },
  { id: "minutes", label: "รายงานการประชุม" },
  { id: "interview", label: "สัมภาษณ์" },
  { id: "sales", label: "คุยกับลูกค้า" },
  { id: "custom", label: "กำหนดเอง" },
] as const;

export const MAX_CUSTOM_CHARS = 500;

export type SummaryTemplateChoice = { template: string; instructions: string };

export type MeetingDocument = {
  title: string;
  exportedAt: string;
  sections: { heading: string; paragraphs: string[]; bullets: string[] }[];
  transcript: { time: string; speaker: string; text: string }[];
};

export function exportFailureMessage(error: unknown): string {
  const text = error instanceof Error ? error.message : String(error);
  if (text.includes("nothing_to_export")) return "ยังไม่มีสรุปหรือ transcript ให้ส่งออก";
  if (text.includes("summary_template_too_long")) return `คำสั่งยาวเกิน ${MAX_CUSTOM_CHARS} ตัวอักษร`;
  if (text.includes("export_write_failed")) return "เขียนไฟล์ไม่ได้ ลองเลือกที่บันทึกอื่น หรือปิดไฟล์ที่เปิดค้างไว้";
  return "ทำรายการไม่สำเร็จ ลองใหม่อีกครั้ง";
}
