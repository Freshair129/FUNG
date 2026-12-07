/**
 * Talk metrics for a two-channel recording.
 *
 * Arithmetic over segment timestamps only. It reads which channel a segment
 * came from and when it started and ended; it never reads what was said, and
 * it produces counts and durations, not a judgement of anyone.
 *
 * The channel is where the audio was captured ("mic" or "system"), which is
 * not the same as who spoke: several people can share one channel, and a
 * microphone can pick up loudspeaker sound. Callers should label results by
 * channel.
 *
 * Kept free of `tauri.ts` and React so the formulas can be tested directly.
 */

/** Bump when a formula below changes, so a displayed number names its rule. */
export const TALK_METRICS_FORMULA_VERSION = "talk-metrics/1";

/** Two same-channel segments closer than this belong to one stretch. */
export const CONTINUOUS_GAP_MS = 2000;

export type TalkSegment = {
  channel: string;
  startMs: number;
  endMs: number;
};

export type TalkChannelMetrics = {
  /** Time covered by this channel's segments; time covered twice counts once. */
  talkMs: number;
  segmentCount: number;
  /** Longest run of segments with every pause shorter than CONTINUOUS_GAP_MS. */
  longestStretchMs: number;
};

export type TalkMetrics = {
  formulaVersion: string;
  mic: TalkChannelMetrics;
  system: TalkChannelMetrics;
  /** mic.talkMs / (mic.talkMs + system.talkMs); null when neither has any. */
  micShare: number | null;
  /** Segments that start while the other channel's speech has not ended. */
  overlapCount: number;
  /** What the numbers were computed from. */
  evidence: {
    segmentCount: number;
    ignoredSegmentCount: number;
    firstStartMs: number | null;
    lastEndMs: number | null;
  };
};

type Channel = "mic" | "system";
type Span = { channel: Channel; startMs: number; endMs: number };

function usableSpan(segment: TalkSegment): Span | null {
  if (segment.channel !== "mic" && segment.channel !== "system") return null;
  if (!Number.isFinite(segment.startMs) || !Number.isFinite(segment.endMs)) return null;
  if (segment.endMs <= segment.startMs) return null;
  return { channel: segment.channel, startMs: segment.startMs, endMs: segment.endMs };
}

function channelMetrics(spans: readonly Span[]): TalkChannelMetrics {
  let talkMs = 0;
  let longestStretchMs = 0;
  let coveredUntil = Number.NEGATIVE_INFINITY;
  let stretchStart = 0;
  let stretchEnd = Number.NEGATIVE_INFINITY;

  // `spans` arrive sorted by start time.
  for (const span of spans) {
    if (span.endMs > coveredUntil) {
      talkMs += span.endMs - Math.max(span.startMs, coveredUntil);
      coveredUntil = span.endMs;
    }
    if (span.startMs - stretchEnd < CONTINUOUS_GAP_MS) {
      stretchEnd = Math.max(stretchEnd, span.endMs);
    } else {
      stretchStart = span.startMs;
      stretchEnd = span.endMs;
    }
    longestStretchMs = Math.max(longestStretchMs, stretchEnd - stretchStart);
  }

  return { talkMs, segmentCount: spans.length, longestStretchMs };
}

export function computeTalkMetrics(segments: readonly TalkSegment[]): TalkMetrics {
  const spans: Span[] = [];
  for (const segment of segments) {
    const span = usableSpan(segment);
    if (span) spans.push(span);
  }
  spans.sort((left, right) => (
    left.startMs - right.startMs ||
    left.endMs - right.endMs ||
    left.channel.localeCompare(right.channel)
  ));

  let overlapCount = 0;
  let firstStartMs: number | null = null;
  let lastEndMs: number | null = null;
  const spokenUntil: Record<Channel, number> = {
    mic: Number.NEGATIVE_INFINITY,
    system: Number.NEGATIVE_INFINITY,
  };
  for (const span of spans) {
    const other: Channel = span.channel === "mic" ? "system" : "mic";
    if (span.startMs < spokenUntil[other]) overlapCount += 1;
    spokenUntil[span.channel] = Math.max(spokenUntil[span.channel], span.endMs);
    if (firstStartMs === null) firstStartMs = span.startMs;
    lastEndMs = lastEndMs === null ? span.endMs : Math.max(lastEndMs, span.endMs);
  }

  const mic = channelMetrics(spans.filter((span) => span.channel === "mic"));
  const system = channelMetrics(spans.filter((span) => span.channel === "system"));
  const bothMs = mic.talkMs + system.talkMs;

  return {
    formulaVersion: TALK_METRICS_FORMULA_VERSION,
    mic,
    system,
    micShare: bothMs > 0 ? mic.talkMs / bothMs : null,
    overlapCount,
    evidence: {
      segmentCount: spans.length,
      ignoredSegmentCount: segments.length - spans.length,
      firstStartMs,
      lastEndMs,
    },
  };
}
