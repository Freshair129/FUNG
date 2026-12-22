import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { readLiveLanguage, saveLiveLanguage } from "../src/lib/liveLanguage.ts";

function memoryStorage(initial = {}) {
  const values = new Map(Object.entries(initial));
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, String(value)),
  };
}

test("live language defaults to Thai", () => {
  assert.equal(readLiveLanguage(memoryStorage()), "th");
});

test("the chosen live language survives a restart", () => {
  for (const language of ["th", "en", "auto"]) {
    const storage = memoryStorage();
    saveLiveLanguage(language, storage);
    assert.equal(readLiveLanguage(storage), language);
  }
});

test("unknown or unreadable stored values fall back to Thai", () => {
  assert.equal(readLiveLanguage(memoryStorage({ "fung.live.language.v1": "xx" })), "th");
  const broken = {
    getItem: () => { throw new Error("blocked"); },
    setItem: () => { throw new Error("blocked"); },
  };
  assert.equal(readLiveLanguage(broken), "th");
  assert.doesNotThrow(() => saveLiveLanguage("en", broken));
  assert.equal(readLiveLanguage(undefined), "th");
});

test("the live workspace reads and saves the language choice", () => {
  const source = readFileSync(new URL("../src/components/desktop/LiveWorkspace.tsx", import.meta.url), "utf8");
  assert.match(source, /useState\(\(\) => readLiveLanguage\(\)\)/);
  assert.match(source, /saveLiveLanguage\(event\.target\.value\)/);
});
