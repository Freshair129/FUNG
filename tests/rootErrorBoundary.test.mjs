// @tested tests/rootErrorBoundary.test.mjs
import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import test from "node:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import typescript from "typescript";

const source = await readFile(new URL("../src/components/RootErrorBoundary.tsx", import.meta.url), "utf8");
const directory = await mkdtemp(path.join(os.tmpdir(), "fung-error-boundary-"));
const compiled = typescript
  .transpileModule(source, {
    compilerOptions: {
      target: typescript.ScriptTarget.ES2022,
      module: typescript.ModuleKind.ESNext,
      jsx: typescript.JsxEmit.ReactJSX,
    },
  })
  .outputText.replaceAll('"react/jsx-runtime"', JSON.stringify(import.meta.resolve("react/jsx-runtime")))
  .replaceAll('from "react"', `from ${JSON.stringify(import.meta.resolve("react"))}`);
await writeFile(path.join(directory, "boundary.mjs"), compiled, "utf8");
const { RootErrorBoundary } = await import(pathToFileURL(path.join(directory, "boundary.mjs")).href);
test.after(() => rm(directory, { recursive: true, force: true }));

function Broken() {
  throw new Error("child exploded");
}

// The server renderer does not run boundaries, so this drives the two steps
// React takes on the client with the error a throwing child really raises.
function caught(props) {
  let error;
  try {
    renderToStaticMarkup(createElement(Broken));
  } catch (thrown) {
    error = thrown;
  }
  const boundary = new RootErrorBoundary(props);
  boundary.setState = (next) => Object.assign(boundary.state, next);
  boundary.state = RootErrorBoundary.getDerivedStateFromError(error);
  boundary.componentDidCatch(error, { componentStack: "\n    at Broken" });
  return renderToStaticMarkup(boundary.render());
}

const actions = (reported, report = async (details) => void reported.push(details)) => ({
  report,
  openLogs: async () => {},
  closeWindow: async () => {},
});

test("children are shown until something throws", () => {
  const html = renderToStaticMarkup(createElement(RootErrorBoundary, null, createElement("p", null, "ปกติ")));
  assert.equal(html, "<p>ปกติ</p>");
});

test("a throwing child gives a recovery screen and a log entry", () => {
  const reported = [];
  const html = caught({ children: null, actions: actions(reported) });
  assert.match(html, /role="alert"/);
  for (const label of ["โหลดหน้าใหม่", "คัดลอกรายละเอียด", "เปิดโฟลเดอร์บันทึก", "ปิดแอป"]) {
    assert.match(html, new RegExp(`<button type="button">${label}</button>`));
  }
  assert.match(html, /child exploded[\s\S]*at Broken/);
  assert.equal(reported.length, 1);
  assert.match(reported[0], /child exploded[\s\S]*at Broken/);
});

test("outside the desktop app there is no log folder or window button", () => {
  const html = caught({ children: null });
  assert.match(html, /โหลดหน้าใหม่/);
  assert.doesNotMatch(html, /เปิดโฟลเดอร์บันทึก|ปิดแอป/);
});

test("a log that cannot be written does not hide the screen", () => {
  const html = caught({ children: null, actions: actions([], () => Promise.reject(new Error("no log"))) });
  assert.match(html, /child exploded/);
});

test("the app is mounted inside the boundary with native actions", async () => {
  const [entry, bridge, native] = await Promise.all(
    ["../src/main.tsx", "../src/tauri.ts", "../src-tauri/src/lib.rs"].map((file) =>
      readFile(new URL(file, import.meta.url), "utf8"),
    ),
  );
  assert.match(entry, /<RootErrorBoundary actions=\{errorActions\}>\s*<Suspense/);
  assert.match(bridge, /invoke<void>\("log_ui_error"/);
  assert.match(bridge, /invoke<void>\("open_logs_folder"\)/);
  assert.match(native, /diagnostics::log_ui_error,/);
  assert.match(native, /diagnostics::open_logs_folder,/);
});
