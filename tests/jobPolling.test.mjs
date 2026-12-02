// @req D-MVP-02
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { isTerminalJobStatus, pollJobUntilTerminal, routedTranscriptionOutcome } from "../src/lib/jobPolling.ts";

// A fake clock: sleep advances time instead of waiting, and records each wait.
function clock() {
  let time = 0;
  const waits = [];
  return {
    now: () => time,
    sleep: async (ms) => { waits.push(ms); time += ms; },
    elapsed: () => time,
    waits,
  };
}

function jobsSequence(statuses) {
  let call = 0;
  return async () => {
    const status = statuses[Math.min(call, statuses.length - 1)];
    call += 1;
    return status === null ? [] : [{ id: "job-1", status }];
  };
}

test("a transcription that runs longer than ten minutes is still followed to completion (issue #128)", async () => {
  const fake = clock();
  // 20 minutes of "running", then completed.
  const statuses = [...Array(600 + 120).fill("running"), "completed"];
  const seen = [];
  const job = await pollJobUntilTerminal(jobsSequence(statuses), "job-1", {
    now: fake.now, sleep: fake.sleep, onUpdate: (j) => seen.push(j.status),
  });
  assert.equal(job?.status, "completed");
  assert.ok(fake.elapsed() > 10 * 60_000, "the old loop gave up at 600 polls");
  assert.equal(seen.at(-1), "completed");
  // 1 s polls for the first ten minutes, then 5 s polls.
  assert.deepEqual(fake.waits.slice(0, 600), Array(600).fill(1_000));
  assert.ok(fake.waits.slice(600).every((ms) => ms === 5_000));
});

test("cancelled is terminal", async () => {
  const fake = clock();
  assert.equal((await pollJobUntilTerminal(jobsSequence(["running", "cancelled"]), "job-1", fake))?.status, "cancelled");
  assert.ok(isTerminalJobStatus("failed") && !isTerminalJobStatus("retrying"));
});

test("a job briefly missing from the recent-jobs list is still followed; a job gone for good returns null", async () => {
  const fake = clock();
  const blip = await pollJobUntilTerminal(jobsSequence(["running", null, null, "running", "completed"]), "job-1", fake);
  assert.equal(blip?.status, "completed");
  assert.equal(await pollJobUntilTerminal(jobsSequence(["queued", null]), "job-1", clock()), null);
});

test("polling stops at the hard limit instead of running forever", async () => {
  const fake = clock();
  const job = await pollJobUntilTerminal(async () => [{ id: "job-1", status: "running" }], "job-1", {
    now: fake.now, sleep: fake.sleep, maxWaitMs: 60_000,
  });
  assert.equal(job, null);
  assert.ok(fake.elapsed() >= 60_000 && fake.elapsed() < 70_000);
});

test("every outcome except failure reloads Review", () => {
  assert.equal(routedTranscriptionOutcome({ id: "j", status: "completed" }).reload, true);
  assert.equal(routedTranscriptionOutcome({ id: "j", status: "cancelled" }).reload, true);
  assert.equal(routedTranscriptionOutcome(null).reload, true);
  const failed = routedTranscriptionOutcome({ id: "j", status: "failed", errorMessage: "model missing" });
  assert.equal(failed.reload, false);
  assert.match(failed.notice, /model missing/);
  assert.doesNotMatch(routedTranscriptionOutcome(null).notice, /ยังไม่รายงานผลสุดท้าย · ตรวจสถานะจากรายการงาน$/);
});

test("App uses the shared poller and outcome", () => {
  const app = readFileSync(new URL("../src/App.tsx", import.meta.url), "utf8");
  assert.match(app, /pollJobUntilTerminal\(listJobs, jobId, \{ onUpdate \}\)/);
  assert.match(app, /const outcome = routedTranscriptionOutcome\(job\);/);
});
