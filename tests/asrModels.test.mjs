import test from "node:test";
import assert from "node:assert/strict";
import { canDownload, describeModelState, formatBytes, progressPercent } from "../src/lib/asrModels.ts";

// Spec: docs/specs/2026-12-08-asr-model-download-spec.md (candidate; no requirement id assigned yet)

test("sizes are shown in MB or GB and an unknown size is a dash", () => {
  assert.equal(formatBytes(0), "—");
  assert.equal(formatBytes(Number.NaN), "—");
  assert.equal(formatBytes(1), "1 MB");
  assert.equal(formatBytes(115_283_854), "110 MB");
  assert.equal(formatBytes(1_617_884_929), "1.5 GB");
});

test("progress never leaves 0 to 100", () => {
  assert.equal(progressPercent(null), 0);
  assert.equal(progressPercent({ doneBytes: 5, totalBytes: 0, doneFiles: 0, totalFiles: 1 }), 0);
  assert.equal(progressPercent({ doneBytes: 50, totalBytes: 200, doneFiles: 0, totalFiles: 1 }), 25);
  assert.equal(progressPercent({ doneBytes: 500, totalBytes: 200, doneFiles: 1, totalFiles: 1 }), 100);
  assert.equal(progressPercent({ doneBytes: -5, totalBytes: 200, doneFiles: 0, totalFiles: 1 }), 0);
});

test("an unpinned model says it is not ready and offers no download", () => {
  assert.equal(describeModelState("unpinned", false), "ยังไม่พร้อมให้ดาวน์โหลดในแอป");
  assert.equal(canDownload("unpinned", false), false);
  assert.equal(canDownload("ready", false), false);
  assert.equal(canDownload("notInstalled", false), true);
  assert.equal(canDownload("notInstalled", true), false);
  assert.equal(describeModelState("notInstalled", true), "กำลังดาวน์โหลด");
  assert.equal(describeModelState("ready", false), "ติดตั้งแล้ว");
});
