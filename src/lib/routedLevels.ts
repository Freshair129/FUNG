// B-32: pure mapping from the native `capture-route-level` event to what the
// Live workspace shows. No Tauri imports so it runs under `node --test`.

export type RoutedLevelSourceEvent = {
  sourceId: string;
  peakPercent: number;
  rmsPercent: number;
};

export type RoutedLevelEvent = {
  recordingId: string;
  sources: RoutedLevelSourceEvent[];
};

export type RoutedLevelSample = {
  peakPercent: number;
  rmsPercent: number;
  /** Peak with a slow decay so short peaks stay visible between events. */
  heldPeakPercent: number;
  observedAt: number;
};

export type RoutedLevelState = Readonly<Record<string, RoutedLevelSample>>;

/** Native emits about every 100 ms; no event for this long means "no signal info". */
export const ROUTED_LEVEL_STALE_MS = 1500;
/** Percent points the held peak falls per second. */
export const ROUTED_PEAK_DECAY_PER_SECOND = 40;
export const ROUTED_LEVEL_CLIP_PERCENT = 98;

export type RoutedLevelBucket = "none" | "low" | "medium" | "high" | "clipping";

export const ROUTED_LEVEL_BUCKET_LABELS: Record<RoutedLevelBucket, string> = {
  none: "ไม่มีเสียง",
  low: "เบา",
  medium: "ปานกลาง",
  high: "ดัง",
  clipping: "ใกล้แตก",
};

export function clampPercent(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return 0;
  return Math.max(0, Math.min(100, Math.round(value)));
}

/** Returns null when the payload is not a usable event for this recording. */
export function parseRoutedLevelEvent(payload: unknown, recordingId: string | null): RoutedLevelEvent | null {
  if (!recordingId || typeof payload !== "object" || payload === null) return null;
  const candidate = payload as { recordingId?: unknown; sources?: unknown };
  if (candidate.recordingId !== recordingId || !Array.isArray(candidate.sources)) return null;
  const sources: RoutedLevelSourceEvent[] = [];
  for (const entry of candidate.sources.slice(0, 8)) {
    if (typeof entry !== "object" || entry === null) continue;
    const row = entry as Record<string, unknown>;
    if (typeof row.sourceId !== "string" || row.sourceId.length === 0) continue;
    sources.push({
      sourceId: row.sourceId,
      peakPercent: clampPercent(row.peakPercent),
      rmsPercent: clampPercent(row.rmsPercent),
    });
  }
  return { recordingId, sources };
}

export function applyRoutedLevelEvent(
  state: RoutedLevelState,
  event: RoutedLevelEvent,
  now: number,
): RoutedLevelState {
  const next: Record<string, RoutedLevelSample> = { ...state };
  for (const source of event.sources) {
    const previous = state[source.sourceId];
    const decayed = previous
      ? Math.max(0, previous.heldPeakPercent - ((now - previous.observedAt) / 1000) * ROUTED_PEAK_DECAY_PER_SECOND)
      : 0;
    next[source.sourceId] = {
      peakPercent: source.peakPercent,
      rmsPercent: source.rmsPercent,
      heldPeakPercent: Math.round(Math.max(source.peakPercent, decayed)),
      observedAt: now,
    };
  }
  return next;
}

export function levelBucket(peakPercent: number): RoutedLevelBucket {
  if (peakPercent >= ROUTED_LEVEL_CLIP_PERCENT) return "clipping";
  if (peakPercent >= 60) return "high";
  if (peakPercent >= 20) return "medium";
  if (peakPercent >= 3) return "low";
  return "none";
}

export type RoutedMeterView = {
  /** Bar fill, from RMS. */
  fillPercent: number;
  /** Peak-hold marker position. */
  holdPercent: number;
  bucket: RoutedLevelBucket | "unknown";
  /** Thai text alternative; also used as aria-valuetext. */
  text: string;
};

/** Bottom of the live header meter's scale, in dBFS. */
const LIVE_METER_FLOOR_DB = -50;

/**
 * State of a mic/system header meter. The fill is in decibels because quiet
 * speech peaks at only a few percent of full scale. `audible` also drives the
 * silent-mic warning, so the bar's state and the warning cannot disagree.
 */
export function liveMeterView(
  sample: { levelPercent: number; waveform: readonly number[]; observedAt: number } | null,
): { fillPercent: number; audible: boolean; text: string } {
  if (!sample) return { fillPercent: 0, audible: false, text: "รอสัญญาณ" };
  const peak = clampPercent(Math.max(sample.levelPercent, ...sample.waveform));
  const db = peak > 0 ? 20 * Math.log10(peak / 100) : LIVE_METER_FLOOR_DB;
  const audible = levelBucket(peak) !== "none";
  return {
    fillPercent: clampPercent((1 - db / LIVE_METER_FLOOR_DB) * 100),
    audible,
    text: audible ? "ได้ยินเสียง" : "เงียบ",
  };
}

export function routedMeterView(sample: RoutedLevelSample | undefined, now: number): RoutedMeterView {
  if (!sample || now - sample.observedAt > ROUTED_LEVEL_STALE_MS) {
    return { fillPercent: 0, holdPercent: 0, bucket: "unknown", text: "ยังไม่มีข้อมูลระดับเสียง" };
  }
  const bucket = levelBucket(sample.peakPercent);
  return {
    fillPercent: sample.rmsPercent,
    holdPercent: sample.heldPeakPercent,
    bucket,
    text: `ระดับเสียง ${ROUTED_LEVEL_BUCKET_LABELS[bucket]}`,
  };
}
