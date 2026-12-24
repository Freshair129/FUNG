/**
 * Wording for the hosted-account block in Settings.
 *
 * `VITE_SUPABASE_URL` and `VITE_FUNG_WEB_APP_URL` are fixed when the frontend
 * is built, so a missing value is a property of this build, not something the
 * person using it left unconfigured. The same panel renders in the installed
 * desktop app and in a browser, so the message names the surface it is on.
 */
export type AccountPortalBuild = {
  supabaseUrl: string | undefined;
  portalUrl: string | undefined;
  desktop: boolean;
};

export function describeAccountPortalBuild({ supabaseUrl, portalUrl, desktop }: AccountPortalBuild): {
  configured: boolean;
  hint: string;
} {
  const surface = desktop ? "แอปเดสก์ท็อปเวอร์ชันนี้" : "หน้าเว็บเวอร์ชันนี้";
  const missing: string[] = [];
  if (!supabaseUrl) missing.push("บริการยืนยันตัวตน");
  if (!portalUrl?.startsWith("https://")) missing.push("ที่อยู่พอร์ทัลบัญชี (https)");

  if (missing.length === 0) {
    return { configured: true, hint: `${surface}ตั้งค่าบริการยืนยันตัวตนและที่อยู่พอร์ทัลบัญชีไว้แล้ว` };
  }
  return { configured: false, hint: `${surface}ไม่ได้ตั้งค่า${missing.join("และ")}ไว้ตอนสร้างแอป` };
}

/**
 * A Tauri command rejects with a plain string, a browser failure with an
 * `Error`; both have to be read, or the desktop loses the real reason.
 */
export function describeAccountPortalError(error: unknown): string {
  const detail = error instanceof Error ? error.message : typeof error === "string" ? error : "";
  // Native `FUNG_WEB_APP_URL ...` errors and the browser fallback in tauri.ts.
  if (/FUNG_WEB_APP_URL is not configured|account portal is not configured/.test(detail)) {
    return "เปิดพอร์ทัลบัญชีไม่ได้: ยังไม่ได้กำหนดที่อยู่พอร์ทัลบัญชีให้ FUNG";
  }
  if (/FUNG_WEB_APP_URL (is invalid|must be)/.test(detail)) {
    return "เปิดพอร์ทัลบัญชีไม่ได้: ที่อยู่พอร์ทัลบัญชีที่กำหนดไว้ไม่ถูกต้อง (ต้องเป็น https)";
  }
  return detail ? `เปิดพอร์ทัลบัญชีไม่ได้: ${detail}` : "เปิดพอร์ทัลบัญชีไม่ได้";
}
