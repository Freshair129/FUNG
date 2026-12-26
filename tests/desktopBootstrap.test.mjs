// @req FR-101
// @tested tests/desktopBootstrap.test.mjs
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";

import {
  hasSupabaseConfig,
  isMobileTauriPlatform,
  requiresSupabaseConfig,
  resolveBodySurface,
  resolveRootRoute,
} from "../src/lib/bootstrap.ts";

test("Tauri root boots the desktop app without Supabase configuration", () => {
  assert.equal(
    resolveRootRoute({
      path: "/",
      surface: null,
      isTauriRuntime: true,
      isMobilePlatform: false,
      mobileViewport: false,
    }),
    "desktop",
  );
  assert.equal(resolveBodySurface({ path: "/", isTauriRuntime: true }), "app");
  assert.equal(hasSupabaseConfig(undefined), false);
  assert.equal(hasSupabaseConfig({ VITE_SUPABASE_URL: "", VITE_SUPABASE_ANON_KEY: "" }), false);
});

test("web root keeps the landing surface", () => {
  assert.equal(
    resolveRootRoute({
      path: "/",
      surface: null,
      isTauriRuntime: false,
      isMobilePlatform: false,
      mobileViewport: false,
    }),
    "landing",
  );
  assert.equal(resolveBodySurface({ path: "/", isTauriRuntime: false }), "landing");
});

test("desktop bootstrap keeps Supabase consumers behind lazy boundaries", async () => {
  const [mainSource, appSource, settingsSource] = await Promise.all([
    readFile(new URL("../src/main.tsx", import.meta.url), "utf8"),
    readFile(new URL("../src/App.tsx", import.meta.url), "utf8"),
    readFile(new URL("../src/components/SettingsPanel.tsx", import.meta.url), "utf8"),
  ]);

  assert.doesNotMatch(mainSource, /^import .*\.\/landing\/LandingPage/m);
  assert.doesNotMatch(mainSource, /^import .*\.\/mobile\/MobileApp/m);
  assert.doesNotMatch(mainSource, /^import .*\.\/web\/AuthGuard/m);
  assert.match(mainSource, /^import \{ App \} from "\.\/App";/m);
  assert.doesNotMatch(mainSource, /import\("\.\/App"\)/);

  // AccountLoginPanel now mounts inside SettingsPanel (consolidated behind
  // the rail's single Settings entry point) rather than directly in
  // App.tsx, so it's SettingsPanel's lazy boundary that matters here -- App
  // itself must not statically or dynamically reference it at all anymore.
  // DevicePairingPanel still mounts directly from App.tsx (its own rail
  // button), so that half is unchanged.
  assert.doesNotMatch(appSource, /\.\/components\/AccountLoginPanel"/);
  assert.doesNotMatch(appSource, /^import .*\.\/components\/DevicePairingPanel"/m);
  assert.match(appSource, /import\("\.\/components\/DevicePairingPanel"\)/);

  assert.doesNotMatch(settingsSource, /^import .*\.\/AccountLoginPanel"/m);
  assert.match(settingsSource, /import\("\.\/AccountLoginPanel"\)/);
});

test("Studio navigation remains in the bottom dock rather than a mounted sidebar", async () => {
  const shell = await readFile(new URL("../src/components/desktop/DesktopShell.tsx", import.meta.url), "utf8");
  const css = await readFile(new URL("../src/components/desktop/DesktopStudio.css", import.meta.url), "utf8");

  assert.match(shell, /<footer className="desktop-shell__dock"/);
  assert.match(shell, /<SurfaceNavigation activeSurface=\{activeSurface\}/);
  assert.doesNotMatch(shell, /<aside[^>]*className="desktop-shell__sidebar"/);
  assert.match(css, /grid-template-areas:\s*"capture"\s*"body"\s*"dock"/);
});

test("pairing loads its overlay independently of the lazy Settings chunk", async () => {
  const source = await readFile(new URL("../src/components/DevicePairingPanel.tsx", import.meta.url), "utf8");
  assert.match(source, /import "\.\/AccountLoginPanel\.css"/);
  assert.match(source, /aria-modal=\{modal \|\| undefined\}/);
  assert.match(source, /event\.key === "Escape"/);
});

test("recording entry routes to the active Live surface", async () => {
  const appSource = await readFile(new URL("../src/App.tsx", import.meta.url), "utf8");
  const shellSource = await readFile(
    new URL("../src/components/desktop/DesktopShell.tsx", import.meta.url),
    "utf8",
  );
  const actionIndex = appSource.indexOf("startRecording:");
  const actionEnd = appSource.indexOf("stopRecording:", actionIndex);
  const startAction = appSource.slice(actionIndex, actionEnd);

  assert.notEqual(actionIndex, -1);
  assert.match(startAction, /setActiveSurface\("live"\)/);
  assert.doesNotMatch(startAction, /setRecording/);
  assert.doesNotMatch(shellSource, /label=\{captureLifecycle[^}]*เริ่มบันทึก/);
  assert.doesNotMatch(shellSource, /label="หยุดบันทึก"/);
});

test("the Android shell boots the mobile app, not the desktop shell", () => {
  // Regression: `isTauriRuntime` alone routed every Tauri runtime — Android
  // included — to the fixed-width desktop shell, so the whole src/mobile/
  // tree was unreachable on the device it was written for.
  assert.equal(
    resolveRootRoute({
      path: "/",
      surface: null,
      isTauriRuntime: true,
      isMobilePlatform: true,
      mobileViewport: true,
    }),
    "mobile",
  );
});

test("an explicit surface parameter still overrides platform detection", () => {
  assert.equal(
    resolveRootRoute({
      path: "/",
      surface: "desktop",
      isTauriRuntime: true,
      isMobilePlatform: true,
      mobileViewport: true,
    }),
    "desktop",
  );
  assert.equal(
    resolveRootRoute({
      path: "/",
      surface: "mobile",
      isTauriRuntime: true,
      isMobilePlatform: false,
      mobileViewport: false,
    }),
    "mobile",
  );
});

test("mobile Tauri platforms are detected from the webview user agent", () => {
  const android =
    "Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) " +
    "Chrome/125.0.0.0 Mobile Safari/537.36";
  const windows =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) " +
    "Chrome/125.0.0.0 Safari/537.36";
  const ipad = "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15";

  assert.equal(isMobileTauriPlatform(android), true);
  assert.equal(isMobileTauriPlatform(ipad), true);
  assert.equal(isMobileTauriPlatform(windows), false);
});

test("neither Tauri shell is blocked by a missing Supabase configuration", () => {
  // Capture, transcription and local review never touch Supabase; gating them
  // on a cloud credential would turn local-first operation into an error page.
  assert.equal(requiresSupabaseConfig("desktop", true), false);
  assert.equal(requiresSupabaseConfig("mobile", true), false);
  // The browser-only surfaces have nothing to show without a session.
  assert.equal(requiresSupabaseConfig("mobile", false), true);
  assert.equal(requiresSupabaseConfig("dashboard", false), true);
  assert.equal(requiresSupabaseConfig("auth-callback", false), true);
  assert.equal(requiresSupabaseConfig("landing", false), false);
});

test("the desktop shell can reach the backup panel", async () => {
  // Regression: every backup command's only caller lived in src/web/, a
  // surface the Tauri runtime can never route to, so none of them were
  // reachable from the app that can actually run them.
  //
  // BackupPanel now mounts inside SettingsPanel (consolidated behind the
  // rail's single Settings entry point) rather than directly in App.tsx, so
  // this checks the whole chain: App.tsx wires its real native bridge into
  // SettingsPanel, and SettingsPanel forwards that same bridge into
  // BackupPanel — not just that BackupPanel appears somewhere.
  const appSource = await readFile(new URL("../src/App.tsx", import.meta.url), "utf8");
  assert.match(appSource, /import\("\.\/components\/SettingsPanel"\)/);
  // Matches the mount and its native bridge without pinning the prop list, so
  // adding a prop is not a test failure while removing the bridge still is.
  // Non-greedy [\s\S]*? (not [^>]*) because an earlier prop's arrow function
  // (e.g. onClose={() => ...}) contains its own ">", which would otherwise
  // end the match before reaching the invoke prop.
  assert.match(appSource, /<SettingsPanel[\s\S]*?invoke=\{nativeInvoke\}/);

  const settingsSource = await readFile(
    new URL("../src/components/SettingsPanel.tsx", import.meta.url),
    "utf8",
  );
  assert.match(settingsSource, /import\("\.\/BackupPanel"\)/);
  assert.match(settingsSource, /<BackupPanel[^>]*invoke=\{invoke\}/);

  const panelSource = await readFile(
    new URL("../src/components/BackupPanel.tsx", import.meta.url),
    "utf8",
  );
  for (const command of [
    "backup_status",
    "backup_list_archives",
    "backup_generate_recovery_phrase",
    "backup_run",
    "backup_restore",
    "backup_restore_select_target",
    "filesystem_backup_select_root",
  ]) {
    const flow = await readFile(new URL("../src/lib/backupFlow.ts", import.meta.url), "utf8");
    assert.ok(flow.includes(command), `backupFlow must still invoke ${command}`);
  }
  assert.match(panelSource, /from "\.\.\/lib\/backupFlow"/);
});

test("the settings panel shows the version of the running app", async () => {
  // The number comes from the native health call, so it names the installed
  // binary and not whatever the web bundle was built from.
  const [appSource, settingsSource] = await Promise.all([
    readFile(new URL("../src/App.tsx", import.meta.url), "utf8"),
    readFile(new URL("../src/components/SettingsPanel.tsx", import.meta.url), "utf8"),
  ]);
  assert.match(appSource, /<SettingsPanel[\s\S]*?appVersion=\{health\?\.version\}/);
  assert.match(settingsSource, /appVersion && [\s\S]{0,120}รุ่น \{appVersion\}/);
});

test("settings can export diagnostics through the registered native command", async () => {
  const [settings, bridge, native] = await Promise.all(
    ["../src/components/SettingsPanel.tsx", "../src/tauri.ts", "../src-tauri/src/lib.rs"].map((path) =>
      readFile(new URL(path, import.meta.url), "utf8"),
    ),
  );
  assert.match(settings, /ส่งออกข้อมูลวินิจฉัย\s*<\/button>/);
  assert.match(settings, /await exportDiagnostics\(\)/);
  assert.match(bridge, /invoke<string \| null>\("export_diagnostics"\)/);
  assert.match(native, /diagnostics::export_diagnostics,/);
});
