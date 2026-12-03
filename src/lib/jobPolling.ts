// Polling a background job until it reaches a terminal state.
//
// Issue #128: the old loop gave up after 600 one-second polls. A long
// recording's transcription runs longer than ten minutes, so the poll gave up
// while the job was still running, Review never reloaded the transcript, and
// the "not final" banner stayed until the app restarted.

export const TERMINAL_JOB_STATUSES = ["completed", "failed", "cancelled"] as const;

export type PolledJob = { id: string; status: string };

export type PollOptions<J extends PolledJob> = {
  onUpdate?: (job: J) => void;
  sleep?: (ms: number) => Promise<void>;
  now?: () => number;
  /** Poll every second at first, then less often for long jobs. */
  fastIntervalMs?: number;
  slowIntervalMs?: number;
  fastPhaseMs?: number;
  /** Hard stop so a stuck job cannot poll forever. */
  maxWaitMs?: number;
  /**
   * `list_jobs` returns only the newest jobs, so a long job can drop out of
   * one read while newer jobs are queued. Tolerate a few misses before
   * treating the job as gone.
   */
  missingPollsAllowed?: number;
};

export function isTerminalJobStatus(status: string): boolean {
  return (TERMINAL_JOB_STATUSES as readonly string[]).includes(status);
}

/**
 * Returns the job once it is completed, failed or cancelled. Returns `null`
 * when the job is no longer listed or the hard limit is reached; callers
 * must still reload what the job may have produced in that case.
 */
export async function pollJobUntilTerminal<J extends PolledJob>(
  listJobs: () => Promise<J[]>,
  jobId: string,
  options: PollOptions<J> = {},
): Promise<J | null> {
  const sleep = options.sleep ?? ((ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms)));
  const now = options.now ?? (() => Date.now());
  const fastIntervalMs = options.fastIntervalMs ?? 1_000;
  const slowIntervalMs = options.slowIntervalMs ?? 5_000;
  const fastPhaseMs = options.fastPhaseMs ?? 10 * 60_000;
  const maxWaitMs = options.maxWaitMs ?? 6 * 60 * 60_000;
  const missingPollsAllowed = options.missingPollsAllowed ?? 3;
  const started = now();
  let missing = 0;
  for (;;) {
    const job = (await listJobs()).find((entry) => entry.id === jobId);
    if (job) {
      missing = 0;
      options.onUpdate?.(job);
      if (isTerminalJobStatus(job.status)) return job;
    } else {
      missing += 1;
      if (missing > missingPollsAllowed) return null;
    }
    const elapsed = now() - started;
    if (elapsed >= maxWaitMs) return null;
    await sleep(elapsed < fastPhaseMs ? fastIntervalMs : slowIntervalMs);
  }
}

/**
 * What Review does when a routed recording's transcription poll ends.
 * Every outcome except a failure reloads the recording, because the
 * transcript may exist even when the job's final state is unknown.
 */
export function routedTranscriptionOutcome(
  job: (PolledJob & { errorMessage?: string | null }) | null,
): { reload: boolean; notice: string } {
  if (job?.status === "completed") {
    return { reload: true, notice: "ถอดความเสร็จแล้ว · ตรวจสอบ transcript ในบันทึกย้อนหลังได้" };
  }
  if (job?.status === "failed") {
    return {
      reload: false,
      notice: job.errorMessage
        ? `ถอดความไม่สำเร็จ: ${job.errorMessage}`
        : "ถอดความไม่สำเร็จ · เปิดบันทึกย้อนหลังเพื่อตรวจสถานะงาน",
    };
  }
  if (job?.status === "cancelled") {
    return { reload: true, notice: "งานถอดความถูกยกเลิก · โหลดบันทึกย้อนหลังใหม่แล้ว" };
  }
  return {
    reload: true,
    notice: "ไม่พบสถานะสุดท้ายของงานถอดความ · โหลดบันทึกย้อนหลังใหม่แล้ว ถ้ายังไม่มี transcript ให้ตรวจที่รายการงาน",
  };
}
