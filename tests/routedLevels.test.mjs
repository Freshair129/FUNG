// @req B-32 (spec: docs/specs/2026-12-13-routed-source-level-meter-design.md)
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  ROUTED_LEVEL_STALE_MS,
  applyRoutedLevelEvent,
  clampPercent,
  levelBucket,
  parseRoutedLevelEvent,
  routedMeterView,
} from "../src/lib/routedLevels.ts";

const event = (sources) => ({ recordingId: "rec-1", sources });

test("clampPercent rounds, clamps and rejects non-numbers", () => {
  assert.equal(clampPercent(49.6), 50);
  assert.equal(clampPercent(-5), 0);
  assert.equal(clampPercent(250), 100);
  assert.equal(clampPercent(Number.NaN), 0);
  assert.equal(clampPercent("90"), 0);
  assert.equal(clampPercent(undefined), 0);
});

test("parse accepts only events for the active recording", () => {
  const payload = event([{ sourceId: "a", peakPercent: 80, rmsPercent: 30 }]);
  assert.deepEqual(parseRoutedLevelEvent(payload, "rec-1")?.sources, payload.sources);
  assert.equal(parseRoutedLevelEvent(payload, "other"), null);
  assert.equal(parseRoutedLevelEvent(payload, null), null);
  assert.equal(parseRoutedLevelEvent(null, "rec-1"), null);
  assert.equal(parseRoutedLevelEvent({ recordingId: "rec-1", sources: "x" }, "rec-1"), null);
});

test("parse drops malformed rows, clamps values and caps the row count", () => {
  const parsed = parseRoutedLevelEvent(
    event([
      { sourceId: "", peakPercent: 1, rmsPercent: 1 },
      { sourceId: 7, peakPercent: 1, rmsPercent: 1 },
      null,
      { sourceId: "ok", peakPercent: 400, rmsPercent: -1 },
      ...Array.from({ length: 20 }, (_, i) => ({ sourceId: `s${i}`, peakPercent: 1, rmsPercent: 1 })),
    ]),
    "rec-1",
  );
  assert.equal(parsed.sources[0].sourceId, "ok");
  assert.equal(parsed.sources[0].peakPercent, 100);
  assert.equal(parsed.sources[0].rmsPercent, 0);
  assert.ok(parsed.sources.length <= 8);
});

test("buckets split at 3, 20, 60 and 98 percent peak", () => {
  assert.equal(levelBucket(0), "none");
  assert.equal(levelBucket(2), "none");
  assert.equal(levelBucket(3), "low");
  assert.equal(levelBucket(19), "low");
  assert.equal(levelBucket(20), "medium");
  assert.equal(levelBucket(59), "medium");
  assert.equal(levelBucket(60), "high");
  assert.equal(levelBucket(97), "high");
  assert.equal(levelBucket(98), "clipping");
});

test("peak hold keeps a short peak and then decays", () => {
  let state = applyRoutedLevelEvent({}, event([{ sourceId: "a", peakPercent: 90, rmsPercent: 40 }]), 0);
  assert.equal(state.a.heldPeakPercent, 90);
  state = applyRoutedLevelEvent(state, event([{ sourceId: "a", peakPercent: 10, rmsPercent: 5 }]), 500);
  assert.equal(state.a.heldPeakPercent, 70); // 90 - 0.5 s * 40
  assert.equal(state.a.peakPercent, 10);
  state = applyRoutedLevelEvent(state, event([{ sourceId: "a", peakPercent: 0, rmsPercent: 0 }]), 5000);
  assert.equal(state.a.heldPeakPercent, 0);
});

test("a source missing from an event keeps its last sample for staleness handling", () => {
  let state = applyRoutedLevelEvent({}, event([{ sourceId: "a", peakPercent: 50, rmsPercent: 20 }]), 0);
  state = applyRoutedLevelEvent(state, event([{ sourceId: "b", peakPercent: 5, rmsPercent: 2 }]), 100);
  assert.equal(state.a.peakPercent, 50);
  assert.equal(state.b.peakPercent, 5);
});

test("meter view has a Thai text alternative and goes stale", () => {
  const state = applyRoutedLevelEvent({}, event([{ sourceId: "a", peakPercent: 99, rmsPercent: 70 }]), 1000);
  const live = routedMeterView(state.a, 1100);
  assert.equal(live.bucket, "clipping");
  assert.equal(live.fillPercent, 70);
  assert.equal(live.text, "ระดับเสียง ใกล้แตก");
  const stale = routedMeterView(state.a, 1000 + ROUTED_LEVEL_STALE_MS + 1);
  assert.equal(stale.bucket, "unknown");
  assert.equal(stale.fillPercent, 0);
  assert.equal(stale.text, "ยังไม่มีข้อมูลระดับเสียง");
  assert.equal(routedMeterView(undefined, 0).bucket, "unknown");
});

test("live workspace renders the meter outside the aria-live block", () => {
  const source = readFileSync(new URL("../src/components/desktop/LiveWorkspace.tsx", import.meta.url), "utf8");
  assert.match(source, /role="meter"/);
  assert.match(source, /aria-valuetext=\{view\.text\}/);
  const statusBlock = source.slice(source.indexOf('<div role="status" aria-live="polite">'));
  const closeIndex = statusBlock.indexOf("</div>");
  assert.ok(!statusBlock.slice(0, closeIndex).includes("RoutedLevelMeter"));
});
