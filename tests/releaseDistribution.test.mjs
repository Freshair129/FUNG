import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFile, mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";

import {
  DESKTOP_RELEASE_DOWNLOAD_URL,
  DESKTOP_RELEASE_PAGE_URL,
  DESKTOP_RELEASE_SIZE_LABEL,
  DESKTOP_RELEASE_VERSION,
} from "../src/lib/release.ts";

const readJson = async (path) => JSON.parse(await readFile(path, "utf8"));

test("desktop release metadata points to the stable latest Windows asset", () => {
  assert.equal(DESKTOP_RELEASE_VERSION, "0.1.4");
  assert.equal(
    DESKTOP_RELEASE_DOWNLOAD_URL,
    "https://github.com/Freshair129/FUNG-Releases/releases/latest/download/FUNG-windows-x64-setup.exe",
  );
  assert.doesNotMatch(DESKTOP_RELEASE_DOWNLOAD_URL, /Freshair129\/FUNG\/releases/);
});

test("Settings opens only the fixed release page, on click", async () => {
  const read = (path) => readFile(new URL(path, import.meta.url), "utf8");
  const [native, bridge, panel, capability] = await Promise.all([
    read("../src-tauri/src/lib.rs"),
    read("../src/tauri.ts"),
    read("../src/components/SettingsPanel.tsx"),
    read("../src-tauri/capabilities/default.json"),
  ]);

  assert.equal(DESKTOP_RELEASE_PAGE_URL, "https://github.com/Freshair129/FUNG-Releases/releases/latest");
  assert.ok(native.includes(`"${DESKTOP_RELEASE_PAGE_URL}"`), "native URL must match the web preview URL");
  // No parameter but the app handle: the webview cannot choose the destination.
  assert.match(native, /fn open_release_download_page\(app: tauri::AppHandle\)/);
  assert.match(native, /^\s+open_release_download_page,\r?$/m, "the command must be registered");
  assert.doesNotMatch(capability, /opener:/, "the webview gets no opener permission");

  assert.match(bridge, /invoke<void>\("open_release_download_page"\)/);
  assert.match(bridge, /window\.open\(DESKTOP_RELEASE_PAGE_URL, "_blank", "noopener,noreferrer"\)/);
  assert.match(panel, /ตรวจสอบรุ่นใหม่/);
  assert.equal(panel.match(/openReleaseDownloadPage\(/g).length, 1, "called from the click handler only");
  assert.match(panel, /onClick=\{\(\) => \{[^}]*openReleaseDownloadPage\(\)/);
});

test("Tauri release resources include the live worker and portable runtime", async () => {
  const config = await readJson(new URL("../src-tauri/tauri.conf.json", import.meta.url));
  const resources = config.bundle.resources;

  assert.equal(resources["../.venv-whisper"], ".venv-whisper");
  assert.equal(resources["../.venv-whisper-transformers-candidate"], undefined);
  assert.equal(resources["../scripts/transformers-candidate-requirements.txt"], undefined);
  assert.equal(resources["../scripts/transcribe.py"], "scripts/transcribe.py");
  assert.equal(resources["../scripts/transcribe_live.py"], "scripts/transcribe_live.py");
  assert.equal(
    resources["../scripts/transcribe_transformers.py"],
    "scripts/transcribe_transformers.py",
  );
  assert.equal(
    resources["../scripts/transcribe_transformers_live.py"],
    "scripts/transcribe_transformers_live.py",
  );
  assert.equal(resources["../.venv-whisper-qwen-candidate"], undefined);
  assert.equal(resources["../scripts/qwen-candidate-requirements.txt"], undefined);
  assert.equal(
    resources["../scripts/transcribe_qwen_detailed.py"],
    "scripts/transcribe_qwen_detailed.py",
  );
  assert.equal(resources["../scripts/thai_ctc_alignment.py"], "scripts/thai_ctc_alignment.py");
});

test("package and Tauri versions agree with the public release", async () => {
  const packageJson = await readJson(new URL("../package.json", import.meta.url));
  const tauriConfig = await readJson(new URL("../src-tauri/tauri.conf.json", import.meta.url));
  const cargoToml = await readFile(new URL("../src-tauri/Cargo.toml", import.meta.url), "utf8");

  assert.equal(packageJson.version, DESKTOP_RELEASE_VERSION);
  assert.equal(tauriConfig.version, DESKTOP_RELEASE_VERSION);
  assert.match(cargoToml, /^version = "0\.1\.4"$/m);
});

test("release.ts version matches src-tauri/tauri.conf.json (no drift between the two sources of truth)", async () => {
  const tauriConfig = await readJson(new URL("../src-tauri/tauri.conf.json", import.meta.url));

  assert.equal(
    DESKTOP_RELEASE_VERSION,
    tauriConfig.version,
    `DESKTOP_RELEASE_VERSION ("${DESKTOP_RELEASE_VERSION}") in src/lib/release.ts is out of sync with ` +
      `"version" ("${tauriConfig.version}") in src-tauri/tauri.conf.json`,
  );
});

test("landing page exposes a Windows download CTA and unsigned beta notice", async () => {
  const source = await readFile(new URL("../src/landing/LandingPage.tsx", import.meta.url), "utf8");

  assert.match(source, /DESKTOP_RELEASE_DOWNLOAD_URL/);
  assert.match(source, /DESKTOP_PUBLISHED_SIZE_LABEL/);
  assert.match(source, /ดาวน์โหลด FUNG สำหรับ Windows/);
  assert.match(source, /SmartScreen/);
  // The download size must come from the shared constant, not a hardcoded literal.
  assert.doesNotMatch(source, /\d+(\.\d+)?\s*MB/);
});

test("desktop release size label is defined once, next to the version", async () => {
  assert.match(DESKTOP_RELEASE_SIZE_LABEL, /^\d+(\.\d+)?\s*(MB|GB)$/);
});

test("portable runtime staging is pinned and bundles a local model", async () => {
  const source = await readFile(new URL("../scripts/stage_whisper_runtime.ps1", import.meta.url), "utf8");

  assert.match(source, /PythonVersion\s*=\s*'3\.11\.9'/);
  assert.match(
    source,
    /\$pythonSha256 = '009d6bf7e3b2ddca3d784fa09f90fe54336d5b60f0e0f305c37f400bf83cfd3b'/,
    "operational staging must pin the verified Python 3.11.9 embedded archive",
  );
  assert.match(source, /FasterWhisperVersion\s*=\s*'1\.2\.1'/);
  assert.match(source, /\[string\]\$Model\s*=\s*'large-v3-turbo'/);
  assert.match(source, /\[ValidateSet\(\s*'small'\s*,\s*'large-v3-turbo'\s*,\s*'medium'\s*,\s*'large-v3'\s*\)\]/);
  assert.match(source, /manifest\.json/);
  assert.match(source, /SHA256/);
});

test("Thai Transformers candidate staging is pinned, transactional, and space-aware", async () => {
  const source = await readFile(
    new URL("../scripts/stage_whisper_transformers_candidate.ps1", import.meta.url),
    "utf8",
  );

  assert.match(source, /b751db1e8dbfee6561de22ca99fe070282fcf459/);
  assert.match(source, /pytorch_model\.bin/);
  assert.match(source, /e1e0b5b4c9a89d7d60fb795448c3102e07af87fa73c5fce7c0206c6bd99a7e7b/);
  assert.match(source, /pythonVersion\s*=\s*'3\.11\.9'/);
  assert.match(source, /python311\._pth/);
  assert.match(source, /transformers-candidate-requirements\.txt/);
  assert.match(source, /--require-hashes/);
  assert.match(source, /SafetyMarginBytes/);
  assert.match(source, /Move-Item -LiteralPath \$stagingRoot/);
  assert.match(source, /Remove-Item -LiteralPath \$resolvedStagingRoot -Recurse -Force/);
  assert.match(source, /torch = \$dependencyInfo\.torch/);
  assert.match(source, /runtimePackages = \$dependencyInfo\.packages/);
  assert.match(source, /lockfileSha256/);
  assert.match(source, /ConvertTo-Json/);

  const worker = await readFile(
    new URL("../scripts/transcribe_transformers.py", import.meta.url),
    "utf8",
  );
  assert.match(worker, /low_cpu_mem_usage=True/);

  const requirements = await readFile(
    new URL("../scripts/transformers-candidate-requirements.txt", import.meta.url),
    "utf8",
  );
  const rust = await readFile(new URL("../src-tauri/src/lib.rs", import.meta.url), "utf8");
  const pythonArchiveSha256 =
    "009d6bf7e3b2ddca3d784fa09f90fe54336d5b60f0e0f305c37f400bf83cfd3b";
  const lockHash = createHash("sha256").update(requirements).digest("hex");
  assert.ok(
    source.includes(`$pythonSha256 = '${pythonArchiveSha256}'`),
    "candidate staging must retain the verified embedded-Python archive digest",
  );
  assert.ok(
    rust.includes(pythonArchiveSha256),
    "Rust readiness must pin the staged embedded-Python archive digest",
  );
  assert.match(requirements, /torch==2\.14\.0\+cpu/);
  assert.match(requirements, /transformers==5\.17\.0/);
  assert.match(requirements, /accelerate==1\.15\.0/);
  assert.match(requirements, /--hash=sha256:/);
  assert.ok(rust.includes(lockHash), "Rust readiness must pin the candidate dependency lock hash");
});

test("the isolated PDF parser installs the fixed wheel from its SHA-256 pin", async () => {
  const requirements = await readFile("scripts/knowledge-extraction-requirements.txt", "utf8");
  const staging = await readFile("scripts/stage_knowledge_parser_runtime.ps1", "utf8");
  const rust = await readFile("src-tauri/src/meeting_knowledge_windows.rs", "utf8");

  assert.match(requirements, /^pypdf==6\.19\.0 --hash=sha256:[0-9a-f]{64}$/m);
  assert.match(staging, /--require-hashes/);
  assert.match(staging, /pypdfVersion = "6\.19\.0"/);
  assert.match(rust, /manifest\.pypdf_version != "6\.19\.0"/);
});

test("the Qwen candidate lock and Rust readiness pin resolve to the same Accelerate runtime", async () => {
  const requirements = await readFile("scripts/qwen-candidate-requirements.txt", "utf8");
  const staging = await readFile("scripts/stage_whisper_qwen_candidate.ps1", "utf8");
  const rust = await readFile("src-tauri/src/lib.rs", "utf8");
  const lockHash = createHash("sha256").update(requirements).digest("hex");

  assert.match(requirements, /^accelerate==1\.15\.0 \\$/m);
  assert.match(staging, /accelerate -ne '1\.15\.0'/);
  assert.match(rust, /QWEN_CANDIDATE_ACCELERATE_VERSION: &str = "1\.15\.0"/);
  assert.ok(rust.includes(lockHash), "Rust readiness must pin the Qwen dependency lock hash");
});

test("an upgrade replaces every installer-owned resource directory", async () => {
  // NSIS only overwrites the files it installs, so without this hook an
  // upgrade kept the previous version's resources (a whole retired Whisper
  // model). Derived from both configs so a new resource directory fails here
  // until the hook also replaces it.
  const config = await readJson(new URL("../src-tauri/tauri.conf.json", import.meta.url));
  const windowsConfig = await readJson(new URL("../src-tauri/tauri.windows.conf.json", import.meta.url));
  assert.equal(config.bundle.windows?.nsis?.installerHooks, "./windows/installer-hooks.nsh");

  const destinations = [
    ...Object.values(config.bundle.resources),
    ...Object.values(windowsConfig.bundle?.resources ?? {}),
  ];
  const ownedDirectories = [
    ...new Set(destinations.map((destination) => destination.split("/")[0])),
  ].sort();
  assert.deepEqual(ownedDirectories, [".venv-whisper", "knowledge-parser-runtime", "scripts"]);

  const hooks = await readFile(new URL("../src-tauri/windows/installer-hooks.nsh", import.meta.url), "utf8");
  const preinstall = hooks.match(/!macro NSIS_HOOK_PREINSTALL([\s\S]*?)!macroend/)?.[1] ?? "";
  const resources = hooks.match(/!macro FUNG_REMOVE_RESOURCES([\s\S]*?)!macroend/)?.[1] ?? "";
  assert.ok(preinstall.includes("!insertmacro FUNG_REMOVE_RESOURCES"));
  // The runtime directories go wholesale. `scripts` may be the user's own folder,
  // so installerHooks.test.mjs checks that it is emptied file by file.
  const removed = [...resources.matchAll(/^\s*RMDir \/r "\$INSTDIR\\([^"\\]+)"\s*$/gm)].map((m) => m[1]).sort();
  assert.deepEqual(removed, ownedDirectories.filter((name) => name !== "scripts"));
  assert.ok(resources.includes("!insertmacro FUNG_REMOVE_SCRIPTS"));

  // Never the install root itself, only after the running-app check, and only
  // over an existing FUNG install.
  assert.doesNotMatch(preinstall, /RMDir \/r "\$INSTDIR"/);
  assert.ok(
    preinstall.indexOf("CheckIfAppIsRunning") !== -1 &&
      preinstall.indexOf("CheckIfAppIsRunning") < preinstall.indexOf("!insertmacro FUNG_REMOVE_RESOURCES"),
  );
  assert.match(preinstall, /\$\{FileExists\} "\$INSTDIR\\\$\{MAINBINARYNAME\}\.exe"/);
});

test("landing page shows the published release, not the unpublished source version", async () => {
  const landing = await readFile(new URL("../src/landing/LandingPage.tsx", import.meta.url), "utf8");
  assert.match(landing, /DESKTOP_PUBLISHED_VERSION/);
  assert.doesNotMatch(landing, /DESKTOP_RELEASE_VERSION|DESKTOP_RELEASE_SIZE_LABEL/);
});

// The slim installer ships no speech model: each one is downloaded in the app.
async function stageSlimRuntime(extraArgs) {
  const repo = await mkdtemp(join(tmpdir(), "fung-slim-"));
  try {
    await mkdir(join(repo, "scripts"));
    await copyFile(
      new URL("../scripts/build_nsis_slim.ps1", import.meta.url),
      join(repo, "scripts", "build_nsis_slim.ps1"),
    );
    for (const model of ["large-v3-turbo", "openthai-edge", "kept-model"]) {
      await mkdir(join(repo, ".venv-whisper", "models", model), { recursive: true });
      await writeFile(join(repo, ".venv-whisper", "models", model, "weights.bin"), model);
    }
    execFileSync(
      "powershell",
      ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
        join(repo, "scripts", "build_nsis_slim.ps1"), "-StageOnly", ...extraArgs],
      { stdio: "pipe" },
    );
    return (await readdir(join(repo, ".venv-whisper-slim", "models"))).sort();
  } finally {
    await rm(repo, { recursive: true, force: true });
  }
}

const windowsOnly = { skip: process.platform === "win32" ? false : "the installer is built on Windows" };

test("the slim installer runtime leaves out every speech model by default", windowsOnly, async () => {
  assert.deepEqual(await stageSlimRuntime([]), ["kept-model"]);
});

test("a comma-separated -ExcludeModels list is honoured through powershell -File", windowsOnly, async () => {
  assert.deepEqual(await stageSlimRuntime(["-ExcludeModels", "openthai-edge,kept-model"]), ["large-v3-turbo"]);
});

// Thousands of small files make the installer slow, so files that the app
// never loads are left out of the staged copy.
test("the slim installer runtime leaves out caches, library tests and build-only files", windowsOnly, async () => {
  const repo = await mkdtemp(join(tmpdir(), "fung-slim-trim-"));
  const lib = join(".venv-whisper", "Lib", "site-packages", "pkg");
  const kept = ["__init__.py", "native.pyd", join("testing", "__init__.py")];
  const dropped = [
    join("__pycache__", "__init__.cpython-311.pyc"),
    join("tests", "test_pkg.py"),
    "__init__.pyi",
    "native.pxd",
    "native.h",
    "native.c",
    "solver.f",
    "solver.f90",
    "native.lib",
    "native.pdb",
  ];
  try {
    await mkdir(join(repo, "scripts"));
    await copyFile(
      new URL("../scripts/build_nsis_slim.ps1", import.meta.url),
      join(repo, "scripts", "build_nsis_slim.ps1"),
    );
    for (const file of [...kept, ...dropped]) {
      await mkdir(join(repo, lib, file, ".."), { recursive: true });
      await writeFile(join(repo, lib, file), file);
    }
    execFileSync(
      "powershell",
      ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File",
        join(repo, "scripts", "build_nsis_slim.ps1"), "-StageOnly"],
      { stdio: "pipe" },
    );
    const staged = join(repo, ".venv-whisper-slim", "Lib", "site-packages", "pkg");
    const present = async (file) => readFile(join(staged, file)).then(() => true, () => false);
    for (const file of kept) assert.equal(await present(file), true, `${file} must be shipped`);
    for (const file of dropped) assert.equal(await present(file), false, `${file} must be left out`);
    // The source runtime is never trimmed.
    for (const file of dropped) await readFile(join(repo, lib, file));
  } finally {
    await rm(repo, { recursive: true, force: true });
  }
});

// Python writes __pycache__ beside its modules at run time. The installer no
// longer lists those files, so the uninstaller has to remove them itself.
test("uninstall removes the installer-owned folders that Python writes caches into", async () => {
  const hooks = await readFile(new URL("../src-tauri/windows/installer-hooks.nsh", import.meta.url), "utf8");
  const postuninstall = hooks.slice(hooks.indexOf("!macro NSIS_HOOK_POSTUNINSTALL"));
  assert.ok(postuninstall.startsWith("!macro NSIS_HOOK_POSTUNINSTALL"), "post-uninstall hook is missing");
  assert.ok(postuninstall.includes("!insertmacro FUNG_REMOVE_RESOURCES"));
  assert.doesNotMatch(hooks, /RMDir \/r "\$INSTDIR"/);
});

// The web deploy drops whatever .vercelignore matches. A stylesheet that
// imports a dropped file builds locally and in CI, then fails on Vercel.
test("files the web stylesheets import are not dropped from the Vercel upload", async () => {
  const root = fileURLToPath(new URL("..", import.meta.url));
  const imported = [];
  for (const sheet of ["src/styles.css", "src/mobile/mobile.css"]) {
    const css = await readFile(join(root, sheet), "utf8");
    for (const match of css.matchAll(/@import\s+"(\.\.?\/[^"]+)"/g)) {
      imported.push(relative(root, resolve(root, dirname(sheet), match[1])).replaceAll("\\", "/"));
    }
  }
  assert.ok(imported.some((file) => file.startsWith("docs/")), "expected the design token import");
  const check = spawnSync(
    "git",
    ["-c", "core.excludesFile=.vercelignore", "check-ignore", "--no-index", ...imported],
    { cwd: root, encoding: "utf8" },
  );
  // git check-ignore exits 1 when none of the paths is ignored.
  assert.equal(check.status, 1, `dropped from the upload: ${check.stdout}`);
});

// The landing page is designed on light surfaces only. Without a fixed theme the
// design tokens follow the OS, and dark mode puts pale text on those surfaces.
test("landing page pins the light theme whatever the OS prefers", async () => {
  const landing = await readFile(new URL("../src/landing/LandingPage.tsx", import.meta.url), "utf8");
  assert.match(landing, /<main className="landing-page" data-fung-root="true" data-theme="light">/);
});
