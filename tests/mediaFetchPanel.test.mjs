import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

// The link-import panel decides what to show by comparing `blockerCode` with a
// string. The backend produces that string, so both sides are read from source:
// a misspelling leaves the consent button unrendered and nothing else fails.

const rust = readFileSync("src-tauri/src/media_fetch.rs", "utf8");
const types = readFileSync("src/tauri.ts", "utf8");
const panel = readFileSync("src/components/MediaFetchPanel.tsx", "utf8");

const literals = (source) => [...source.matchAll(/"([^"]+)"/g)].map((match) => match[1]);

const backendCodes = [...rust.matchAll(/MediaFetchBlocker::\w+ => "([a-z_]+)",/g)].map(
  (match) => match[1],
);

const readinessType = types.match(/export type MediaFetchReadiness = \{[\s\S]*?\n\};/)?.[0] ?? "";

test("the backend reports the four blocker codes", () => {
  assert.deepEqual(backendCodes, [
    "runtime_missing",
    "worker_missing",
    "dependencies_missing",
    "consent_withheld",
  ]);
});

test("the blockerCode type lists exactly the backend codes", () => {
  const union = readinessType.match(/\n  blockerCode:([^;]+);/)?.[1] ?? "";
  assert.deepEqual(literals(union), backendCodes);
});

test("the panel compares blockerCode only with codes the backend sends", () => {
  const compared = [...panel.matchAll(/blockerCode\s*[!=]==\s*"([^"]+)"/g)].map(
    (match) => match[1],
  );
  assert.ok(compared.includes("consent_withheld"), "the consent state must be recognised");
  for (const code of compared) {
    assert.ok(backendCodes.includes(code), `backend never sends "${code}"`);
  }
});
