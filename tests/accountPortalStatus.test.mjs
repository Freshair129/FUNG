import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

import { describeAccountPortalBuild, describeAccountPortalError } from "../src/lib/accountPortalStatus.ts";

const supabaseUrl = "https://example.supabase.co";
const portalUrl = "https://account.example.test";

test("an unconfigured desktop build is never described as a browser preview", () => {
  for (const config of [
    { supabaseUrl: undefined, portalUrl: undefined },
    { supabaseUrl, portalUrl: undefined },
    { supabaseUrl: undefined, portalUrl },
  ]) {
    const status = describeAccountPortalBuild({ ...config, desktop: true });
    assert.equal(status.configured, false);
    assert.match(status.hint, /^แอปเดสก์ท็อปเวอร์ชันนี้ไม่ได้ตั้งค่า/);
    assert.doesNotMatch(status.hint, /หน้าเว็บ|preview/);
  }
});

test("the hint names only what this build is missing", () => {
  const noPortal = describeAccountPortalBuild({ supabaseUrl, portalUrl: "http://insecure.example.test", desktop: true });
  assert.match(noPortal.hint, /ที่อยู่พอร์ทัลบัญชี/);
  assert.doesNotMatch(noPortal.hint, /ยืนยันตัวตน/);

  const noAuth = describeAccountPortalBuild({ supabaseUrl: "", portalUrl, desktop: false });
  assert.match(noAuth.hint, /^หน้าเว็บเวอร์ชันนี้/);
  assert.match(noAuth.hint, /ยืนยันตัวตน/);
  assert.doesNotMatch(noAuth.hint, /พอร์ทัล/);
});

test("a fully configured build is ready", () => {
  assert.equal(describeAccountPortalBuild({ supabaseUrl, portalUrl, desktop: true }).configured, true);
});

test("a native string rejection keeps its reason", () => {
  assert.match(describeAccountPortalError("invalid input: FUNG_WEB_APP_URL is not configured"), /ยังไม่ได้กำหนดที่อยู่/);
  assert.match(describeAccountPortalError(new Error("The hosted account portal is not configured.")), /ยังไม่ได้กำหนดที่อยู่/);
  assert.match(describeAccountPortalError("invalid input: FUNG_WEB_APP_URL must be a trusted https URL"), /ไม่ถูกต้อง/);
  assert.match(describeAccountPortalError("invalid input: could not open account portal: denied"), /denied/);
  assert.equal(describeAccountPortalError(undefined), "เปิดพอร์ทัลบัญชีไม่ได้");
});

test("the panel renders the wording from this module", () => {
  const panel = readFileSync("src/components/ExternalAccountPanel.tsx", "utf8");
  assert.match(panel, /describeAccountPortalBuild\(/);
  assert.match(panel, /describeAccountPortalError\(/);
  assert.doesNotMatch(panel, /browser preview has no auth endpoint/);
});

test("the native and web account portal defaults are the same page", () => {
  const native = readFileSync("src-tauri/src/native_auth.rs", "utf8");
  const web = readFileSync("src/lib/release.ts", "utf8");
  const url = /DEFAULT_ACCOUNT_PORTAL_URL(?:: &str)? = "([^"]+)"/;
  assert.equal(native.match(url)[1], web.match(url)[1]);
});
