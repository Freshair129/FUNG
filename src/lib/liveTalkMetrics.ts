// @req FR-124 (spec: docs/specs/2026-12-08-live-talk-metrics-spec.md)
/**
 * Talk metrics for a two-channel recording.
 *
 * Arithmetic over segment timestamps, plus the number of text characters a
 * segment holds for the speech rate. It reads which channel a segment came
 * from, when it started and ended and how long its text is; it never reads
 * what was said, and it produces counts and durations, not a judgement of
 * anyone. No composite figure and no threshold gives a number a meaning.
 *
 * The channel is where the audio was captured ("mic" or "system"), which is
 * not the same as who spoke: several people can share one channel, and a
 * microphone can pick up loudspeaker sound. Callers should label results by
 * channel.
 *
 * Kept free of `tauri.ts` and React so the formulas can be tested directly.
 */

/** Bump when a formula below changes, so a displayed number names its rule. */
export const TALK_METRICS_FORMULA_VERSION = "talk-metrics/2";

/** Two same-channel segments closer than this belong to one stretch. */
export const CONTINUOUS_GAP_MS = 2000;

/** Speech rate needs at least this much talk time on a channel, else it is "no data". */
export const MIN_RATE_TALK_MS = 5000;

const COUNTED_CHARACTER = /[\p{L}\p{N}\p{M}]/gu;

/**
 * Text length for the speech rate: Unicode letters, digits and marks, without
 * whitespace or punctuation. Thai has no spaces between words, so a count of
 * words split on whitespace would be wrong for Thai text; characters are not.
 */
export function countSpokenCharacters(text: string): number {
  return (text.match(COUNTED_CHARACTER) ?? []).length;
}

export type TalkSegment = {
  channel: string;
  startMs: number;
  endMs: number;
  /** Counted characters of the segment text (see countSpokenCharacters); omit when unknown. */
  textLength?: number;
};

export type TalkChannelMetrics = {
  /** Time covered by this channel's segments; time covered twice counts once. */
  talkMs: number;
  segmentCount: number;
  /** Longest run of segments with every pause shorter than CONTINUOUS_GAP_MS. */
  longestStretchMs: number;
  /** Counted characters over this channel's segments; null when any segment has no text length. */
  charCount: number | null;
  /**
   * Counted characters per minute of talkMs. Not a count of words and not
   * clamped, so it is only comparable between channels of one recording in one
   * language. Null (no data) when talkMs is under MIN_RATE_TALK_MS or charCount is null.
   */
  charsPerMinute: number | null;
};

export type SilenceMetrics = {
  /** Time inside the span from the first start to the last end that no channel has a segment for. */
  totalMs: number;
  /** Longest single stretch of that time; 0 when there is none. */
  longestGapMs: number;
  /** totalMs over the span; null when there is no span. */
  share: number | null;
};

export type TalkMetrics = {
  formulaVersion: string;
  mic: TalkChannelMetrics;
  system: TalkChannelMetrics;
  /** mic.talkMs / (mic.talkMs + system.talkMs); null when neither has any. */
  micShare: number | null;
  /** Segments that start while the other channel's speech has not ended. */
  overlapCount: number;
  /**
   * Time without a transcribed segment on either channel. It cannot tell a
   * pause from speech the transcriber missed, so it is "time without
   * transcribed speech". Segments on an unknown channel are not counted as
   * speech here either, so read it together with evidence.unknownChannelCount.
   */
  silence: SilenceMetrics;
  /** What the numbers were computed from. */
  evidence: {
    segmentCount: number;
    /** Every segment left out, for either reason below. */
    ignoredSegmentCount: number;
    /**
     * Segments on neither "mic" nor "system". Unlike an unusable span, this is
     * speech the share cannot account for: when it is above zero the share
     * describes only part of the recording and should not be shown as the whole.
     */
    unknownChannelCount: number;
    firstStartMs: number | null;
    lastEndMs: number | null;
  };
};

type Channel = "mic" | "system";
type Span = { channel: Channel; startMs: number; endMs: number; textLength: number | null };

function isKnownChannel(channel: unknown): channel is Channel {
  return channel === "mic" || channel === "system";
}

/**
 * The channel to give a segment read back from storage. The store reports a
 * channel only while it can vouch for one; anything else is "recorded", which
 * the metrics count as unknown.
 */
export function channelOfStoredSegment(captureChannel: string | null | undefined): Channel | "recorded" {
  return isKnownChannel(captureChannel) ? captureChannel : "recorded";
}

function usableSpan(segment: TalkSegment): Span | null {
  if (!isKnownChannel(segment.channel)) return null;
  if (!Number.isFinite(segment.startMs) || !Number.isFinite(segment.endMs)) return null;
  if (segment.endMs <= segment.startMs) return null;
  const textLength =
    typeof segment.textLength === "number" && Number.isFinite(segment.textLength) && segment.textLength >= 0
      ? segment.textLength
      : null;
  return { channel: segment.channel, startMs: segment.startMs, endMs: segment.endMs, textLength };
}

function silenceMetrics(spans: readonly Span[]): SilenceMetrics {
  // `spans` arrive sorted by start time; a gap is time after every earlier span has ended.
  let totalMs = 0;
  let longestGapMs = 0;
  let coveredUntil = Number.NEGATIVE_INFINITY;
  let firstStartMs = Number.POSITIVE_INFINITY;
  for (const span of spans) {
    firstStartMs = Math.min(firstStartMs, span.startMs);
    if (coveredUntil > Number.NEGATIVE_INFINITY && span.startMs > coveredUntil) {
      const gap = span.startMs - coveredUntil;
      totalMs += gap;
      longestGapMs = Math.max(longestGapMs, gap);
    }
    coveredUntil = Math.max(coveredUntil, span.endMs);
  }
  const observedMs = spans.length > 0 ? coveredUntil - firstStartMs : 0;
  return { totalMs, longestGapMs, share: observedMs > 0 ? totalMs / observedMs : null };
}

function channelMetrics(spans: readonly Span[]): TalkChannelMetrics {
  let talkMs = 0;
  let charCount: number | null = 0;
  let longestStretchMs = 0;
  let coveredUntil = Number.NEGATIVE_INFINITY;
  let stretchStart = 0;
  let stretchEnd = Number.NEGATIVE_INFINITY;

  // `spans` arrive sorted by start time.
  for (const span of spans) {
    charCount = charCount === null || span.textLength === null ? null : charCount + span.textLength;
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

  return {
    talkMs,
    segmentCount: spans.length,
    longestStretchMs,
    charCount,
    charsPerMinute: charCount !== null && talkMs >= MIN_RATE_TALK_MS ? charCount / (talkMs / 60000) : null,
  };
}

export function computeTalkMetrics(segments: readonly TalkSegment[]): TalkMetrics {
  const spans: Span[] = [];
  let unknownChannelCount = 0;
  for (const segment of segments) {
    if (!isKnownChannel(segment.channel)) unknownChannelCount += 1;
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
    silence: silenceMetrics(spans),
    evidence: {
      segmentCount: spans.length,
      ignoredSegmentCount: segments.length - spans.length,
      unknownChannelCount,
      firstStartMs,
      lastEndMs,
    },
  };
}
