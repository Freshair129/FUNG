// The NSIS hooks must never remove files the installer did not put there. The
// install folder is chosen by the user and may hold their own `scripts` folder,
// or even be a source checkout.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const hooksPath = join(root, "src-tauri", "windows", "installer-hooks.nsh");
const makensis = join(process.env.LOCALAPPDATA ?? "", "tauri", "NSIS", "makensis.exe");
const nsisSkip = existsSync(makensis) ? false : "makensis (Tauri's NSIS) is not on this machine";

const bundledScripts = ["tauri.conf.json", "tauri.windows.conf.json", "tauri.nsis-slim.conf.json"]
  .flatMap((name) => {
    const config = JSON.parse(readFileSync(join(root, "src-tauri", name), "utf8"));
    return Object.values(config.bundle?.resources ?? {});
  })
  .filter((target) => target?.startsWith("scripts/"));

test("the hooks name every bundled script and never remove the scripts folder wholesale", () => {
  const hooks = readFileSync(hooksPath, "utf8");
  assert.doesNotMatch(hooks, /RMDir\s+\/r\s+"\$INSTDIR\\scripts/i);
  assert.ok(bundledScripts.length > 0);
  for (const target of bundledScripts) {
    const file = target.slice("scripts/".length);
    const entry = file.endsWith(".py")
      ? `!insertmacro FUNG_REMOVE_PY "${file.slice(0, -3)}"`
      : `Delete "$INSTDIR\\scripts\\${file}"`;
    assert.ok(hooks.includes(entry), `installer-hooks.nsh does not remove ${target}`);
  }
});

/** Compile the real hook into a tiny silent installer and run it on `dir`. */
function runHook(hook, dir) {
  const build = mkdtempSync(join(tmpdir(), "fung-hook-build-"));
  const exe = join(build, "hook.exe");
  const script = join(build, "hook.nsi");
  writeFileSync(
    script,
    [
      "Unicode true",
      "!include LogicLib.nsh",
      'Name "hook"',
      `OutFile "${exe}"`,
      "RequestExecutionLevel user",
      "SilentInstall silent",
      '!define MAINBINARYNAME "fung"',
      '!define PRODUCTNAME "FUNG"',
      "!macro CheckIfAppIsRunning binary product",
      "!macroend",
      `!include "${hooksPath}"`,
      "Section",
      `  !insertmacro ${hook}`,
      "SectionEnd",
    ].join("\r\n"),
  );
  execFileSync(makensis, ["/V2", script], { stdio: "pipe" });
  // /D must come last and unquoted.
  execFileSync(exe, ["/S", `/D=${dir}`], { windowsVerbatimArguments: true });
  rmSync(build, { recursive: true, force: true });
}

function installFolder(files) {
  const dir = mkdtempSync(join(tmpdir(), "fung-hook-dir-"));
  for (const file of files) {
    mkdirSync(dirname(join(dir, file)), { recursive: true });
    writeFileSync(join(dir, file), "x");
  }
  return dir;
}

const userFiles = ["scripts/my_tool.py", "scripts/__pycache__/my_tool.cpython-311.pyc"];
const installedScripts = [
  ...bundledScripts,
  "scripts/__pycache__/openthai_edge.cpython-311.pyc",
];
const runtimes = [".venv-whisper/Lib/model.bin", "knowledge-parser-runtime/python.exe"];

for (const hook of ["NSIS_HOOK_PREINSTALL", "NSIS_HOOK_POSTUNINSTALL"]) {
  test(`${hook} removes its own files and keeps the user's`, { skip: nsisSkip }, () => {
    const dir = installFolder(["fung.exe", ...userFiles, ...installedScripts, ...runtimes]);
    runHook(hook, dir);
    for (const file of userFiles) assert.ok(existsSync(join(dir, file)), `removed ${file}`);
    for (const file of [...installedScripts, ...runtimes]) {
      assert.ok(!existsSync(join(dir, file)), `left ${file}`);
    }
    rmSync(dir, { recursive: true, force: true });
  });

  test(`${hook} removes a scripts folder that held only installed files`, { skip: nsisSkip }, () => {
    const dir = installFolder(["fung.exe", ...installedScripts]);
    runHook(hook, dir);
    assert.ok(!existsSync(join(dir, "scripts")));
    rmSync(dir, { recursive: true, force: true });
  });

  test(`${hook} removes nothing from a source checkout`, { skip: nsisSkip }, () => {
    const files = ["fung.exe", ".git/HEAD", ...userFiles, ...installedScripts, ...runtimes];
    const dir = installFolder(files);
    runHook(hook, dir);
    for (const file of files) assert.ok(existsSync(join(dir, file)), `removed ${file}`);
    rmSync(dir, { recursive: true, force: true });
  });
}
