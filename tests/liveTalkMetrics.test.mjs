// @req FR-124 (spec: docs/specs/2026-12-08-live-talk-metrics-spec.md)
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import {
  CONTINUOUS_GAP_MS,
  TALK_METRICS_FORMULA_VERSION,
  channelOfStoredSegment,
  computeTalkMetrics,
} from "../src/lib/liveTalkMetrics.ts";

/**
 * Talk metrics are arithmetic over segment timestamps and nothing else: no
 * model, no text, no score. These pin the formulas so the number on screen
 * can always be re-derived by hand from the transcript beside it.
 */

const seg = (channel, startMs, endMs) => ({ channel, startMs, endMs });

test("no speech is reported as no data, not as an even split", () => {
  const metrics = computeTalkMetrics([]);
  assert.equal(metrics.micShare, null);
  assert.equal(metrics.mic.talkMs, 0);
  assert.equal(metrics.system.talkMs, 0);
  assert.equal(metrics.overlapCount, 0);
  assert.deepEqual(metrics.evidence, {
    segmentCount: 0,
    ignoredSegmentCount: 0,
    unknownChannelCount: 0,
    firstStartMs: null,
    lastEndMs: null,
  });
});

test("share is microphone time over the time of both sides", () => {
  const metrics = computeTalkMetrics([
    seg("mic", 0, 3000),
    seg("system", 3000, 4000),
  ]);
  assert.equal(metrics.mic.talkMs, 3000);
  assert.equal(metrics.system.talkMs, 1000);
  assert.equal(metrics.micShare, 0.75);
  assert.equal(metrics.evidence.segmentCount, 2);
  assert.equal(metrics.evidence.firstStartMs, 0);
  assert.equal(metrics.evidence.lastEndMs, 4000);
});

test("one side alone is a share of one or zero", () => {
  assert.equal(computeTalkMetrics([seg("mic", 0, 1000)]).micShare, 1);
  assert.equal(computeTalkMetrics([seg("system", 0, 1000)]).micShare, 0);
});

test("overlapping segments on the same side are not counted twice", () => {
  // A revised or re-windowed segment can cover time an earlier one already did.
  const metrics = computeTalkMetrics([
    seg("mic", 0, 5000),
    seg("mic", 3000, 8000),
    seg("mic", 4000, 6000),
  ]);
  assert.equal(metrics.mic.talkMs, 8000);
  assert.equal(metrics.mic.segmentCount, 3);
});

test("a stretch continues across pauses shorter than the gap and ends at a longer one", () => {
  const metrics = computeTalkMetrics([
    seg("mic", 0, 4000),
    seg("mic", 4000 + CONTINUOUS_GAP_MS - 1, 9000),
    seg("mic", 9000 + CONTINUOUS_GAP_MS, 12000),
    seg("system", 20000, 21000),
  ]);
  assert.equal(metrics.mic.longestStretchMs, 9000);
  assert.equal(metrics.system.longestStretchMs, 1000);
});

test("a segment that starts while the other side is still speaking is one overlap", () => {
  const metrics = computeTalkMetrics([
    seg("mic", 0, 5000),
    seg("system", 4000, 7000),
    seg("mic", 7000, 9000),
    seg("system", 8500, 9500),
  ]);
  assert.equal(metrics.overlapCount, 2);
});

test("an overlap is still seen when a same-side segment sits in between", () => {
  const metrics = computeTalkMetrics([
    seg("mic", 0, 10000),
    seg("system", 1000, 2000),
    seg("system", 3000, 4000),
  ]);
  assert.equal(metrics.overlapCount, 2);
});

test("segments that touch end to start do not overlap", () => {
  const metrics = computeTalkMetrics([seg("mic", 0, 1000), seg("system", 1000, 2000)]);
  assert.equal(metrics.overlapCount, 0);
});

test("segments without a side or without a usable span are left out and counted as ignored", () => {
  const metrics = computeTalkMetrics([
    seg("file", 0, 60000),
    seg("mic", 500, 500),
    seg("mic", 900, 100),
    seg("system", Number.NaN, 1000),
    seg("mic", 0, 1000),
  ]);
  assert.equal(metrics.mic.talkMs, 1000);
  assert.equal(metrics.micShare, 1);
  assert.equal(metrics.evidence.segmentCount, 1);
  assert.equal(metrics.evidence.ignoredSegmentCount, 4);
});

test("segments with no known channel are counted apart from unusable spans", () => {
  // The two mean different things to a reader: a zero-length span is noise,
  // but speech on an unknown channel is speech the share cannot account for.
  const metrics = computeTalkMetrics([
    seg("mic", 0, 1000),
    seg("recorded", 1000, 9000),
    seg("file", 9000, 9500),
    seg("mic", 500, 500),
  ]);
  assert.equal(metrics.evidence.unknownChannelCount, 2);
  assert.equal(metrics.evidence.ignoredSegmentCount, 3);
  // The arithmetic still reports what it saw; deciding whether that is fit to
  // show belongs to the caller, which has unknownChannelCount to decide with.
  assert.equal(metrics.micShare, 1);
});

test("a stored segment keeps a known channel and is otherwise marked as recorded", () => {
  assert.equal(channelOfStoredSegment("mic"), "mic");
  assert.equal(channelOfStoredSegment("system"), "system");
  assert.equal(channelOfStoredSegment(null), "recorded");
  assert.equal(channelOfStoredSegment(undefined), "recorded");
  assert.equal(channelOfStoredSegment("file"), "recorded");
  assert.equal(channelOfStoredSegment(""), "recorded");
});

test("a recording with only file segments has no share", () => {
  const metrics = computeTalkMetrics([seg("file", 0, 60000)]);
  assert.equal(metrics.micShare, null);
  assert.equal(metrics.evidence.ignoredSegmentCount, 1);
});

test("the result does not depend on the order segments arrive in", () => {
  const ordered = [
    seg("mic", 0, 3000),
    seg("system", 2500, 6000),
    seg("mic", 6500, 9000),
    seg("system", 12000, 13000),
  ];
  const shuffled = [ordered[2], ordered[0], ordered[3], ordered[1]];
  assert.deepEqual(computeTalkMetrics(shuffled), computeTalkMetrics(ordered));
});

test("the input is not reordered or changed", () => {
  const input = [seg("system", 5000, 6000), seg("mic", 0, 1000)];
  const copy = structuredClone(input);
  computeTalkMetrics(input);
  assert.deepEqual(input, copy);
});

test("the formula carries a version so a shown number can be traced to its rule", () => {
  assert.equal(computeTalkMetrics([]).formulaVersion, TALK_METRICS_FORMULA_VERSION);
  assert.match(TALK_METRICS_FORMULA_VERSION, /^talk-metrics\/\d+$/);
});

test("the workspace shows the metrics with their formula version and evidence window", () => {
  const workspace = readFileSync("src/components/desktop/LiveWorkspace.tsx", "utf8");
  assert.match(workspace, /computeTalkMetrics\(segmentFeed\)/, "metrics come from the same segments the transcript shows");
  assert.match(workspace, /talkMetrics\.formulaVersion/, "the formula version is visible");
  assert.match(workspace, /talkMetrics\.evidence\.segmentCount/, "the evidence window is visible");
});

test("a stored segment keeps the channel it was captured on", () => {
  // Without this a transcript reloaded from storage replaces live rows with
  // channel-less ones, and the metrics shrink while the meeting is still on.
  const rust = readFileSync("src-tauri/src/lib.rs", "utf8");
  const api = readFileSync("src/tauri.ts", "utf8");
  const panel = readFileSync("src/components/LiveMeetingPanel.tsx", "utf8");
  assert.match(rust, /struct TranscriptSegment \{[^}]*capture_channel: Option<&'static str>/s, "the read returns the channel");
  assert.match(api, /export type TranscriptSegment = \{[^}]*captureChannel: "mic" \| "system" \| null;/s, "the client type carries it");
  assert.match(panel, /channel: channelOfStoredSegment\(segment\.captureChannel\)/, "the stored row is not relabelled when its channel is known");
});

test("the workspace shows no share while any segment's channel is unknown", () => {
  // After speaker separation, far-side segments no longer carry a channel. A
  // share computed from the rest would read as "the microphone did all the
  // talking", so the card must withhold the number, not footnote it.
  const workspace = readFileSync("src/components/desktop/LiveWorkspace.tsx", "utf8");
  const card = workspace.slice(workspace.indexOf('aria-labelledby="live-talk-title"'), workspace.indexOf('aria-labelledby="live-ask-title"'));
  const unknownGate = card.indexOf("talkMetrics.evidence.unknownChannelCount > 0 ?");
  const firstPercent = card.indexOf("{micSharePercent}%");
  assert.ok(unknownGate > 0, "the card branches on unknown channels");
  assert.ok(firstPercent > unknownGate, "the unknown-channel branch comes before any percentage is rendered");
});

test("the module produces no score and reads no transcript text", () => {
  const source = readFileSync("src/lib/liveTalkMetrics.ts", "utf8");
  assert.doesNotMatch(source, /score|health|\.text\b/i);
});
