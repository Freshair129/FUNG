---
version: "0.1.0"
created_at: "2026-12-08"
last_update: "2026-12-08"
status: "candidate"
superseded_by: null
attributes:
  domain: "meeting-intelligence"
  doc_type: "specification"
  scope: "FUNG Desktop — read-only talk metrics for a two-channel recording (slice S3): talk time, share, stretch, overlap, speech rate and silence"
  language: "English"
---

# FUNG Desktop — Talk metrics (slice S3)

## 1. Classification

| Field | Value |
| --- | --- |
| Complexity | C-2 — pure functions and one read-only card |
| Risk | MEDIUM — numbers about people's speech can be misread as a judgement; see §5 |
| Requirements | FR-124 (talk time by capture channel, built), FR-125 (speech rate and silence, proposed), BR-109, AC-113 in [`LIVE_MEETING_EXTERNAL_RETRIEVAL_REQUIREMENTS.md`](../Desktop/LIVE_MEETING_EXTERNAL_RETRIEVAL_REQUIREMENTS.md) |
| Parent | Slice S3 of [`CALLMD_ARCHITECTURE_COMPARISON.md`](../Desktop/CALLMD_ARCHITECTURE_COMPARISON.md) ("Deterministic metrics") |
| Approval state | `candidate`. Written for owner approval; nothing here is approved until the owner says so. |

## 2. Problem

A person looking back at a meeting, or following one live, may want to know how the
talking was spread. The only honest inputs FUNG has are the timestamps and the capture
channel of each stored segment. This specification fixes what is computed from them, how
it is shown, and what is never done with it.

## 3. Scope

In: counts and durations computed from segment timestamps (and, for rate, the length of
the segment text), shown in a card that names its formula version and its evidence.

Out: any score, grade, ranking or "health" figure; any threshold that decides what a
number means; nudges or recommendations (slice S4, a separate design); anything that
leaves the machine; any language model.

Provenance: the formulas are FUNG's own. Call.md was studied for which questions are
worth asking, and FUNG decided not to copy its code (the comparison document, option B
rejected); Call.md also has no licence file. This specification is the contract that the
code implements.

## 4. Metrics

Input: stored segments with `captureChannel` (`mic`, `system`, or absent), `startMs`,
`endMs` and, for FR-125 only, the number of text characters. A segment whose channel is
not `mic` or `system`, or whose span is not a positive finite length, is left out and
counted (`ignoredSegmentCount`; `unknownChannelCount` for the channel reason). Each
committed segment is counted once: the card reads stored segments, not draft revisions.

| Metric | Definition | Status |
| --- | --- | --- |
| Talk time (per channel) | Time covered by that channel's segments; time covered twice counts once | built (`talk-metrics/1`) |
| Share | `mic.talkMs / (mic.talkMs + system.talkMs)`; no data when both are zero | built |
| Longest stretch (per channel) | Longest run of segments where every pause is under 2 s | built |
| Overlap count | Segments that start while the other channel's speech has not ended | built |
| Speech rate (per channel) | Counted text characters per minute of that channel's talk time; no data when talk time is under 5 s | built in the change after this spec, awaiting approval (`talk-metrics/2`) |
| Silence | Time inside `[first start, last end]` that no channel covers: total, longest single gap, and share of the observed span | built in the change after this spec, awaiting approval (`talk-metrics/2`) |

Speech rate unit. Thai has no spaces between words, so a word count by whitespace is wrong
for Thai text and would look plausible. Rate is therefore counted in characters: Unicode
letters, digits and marks, excluding whitespace and punctuation. It is a rate of writing
volume, not a count of words, so it is compared only between channels of one recording in
one language. It is not clamped, and a very low or high value is shown as it is.
Owner question Q1 (§8) asks whether syllables are wanted instead.

The silence figure is "no channel has a segment here". It cannot tell a pause from speech
the transcriber did not recognise, so the card labels it as time without transcribed
speech.

## 5. Rules

1. No hidden score. Every number on screen is one of §4 and can be re-derived by hand from
   the transcript next to it.
2. A channel is where audio was captured, not who spoke. Labels say "microphone" and
   "system audio"; they never say "you" or "the other side".
3. No threshold turns a number into advice. A band such as "ideal ratio" is not defined.
4. Every displayed set carries `formulaVersion` and its evidence (segments used, segments
   left out, unknown-channel segments, first start, last end). When any segment has an
   unknown channel the share is not shown as the whole recording.
5. A formula change bumps the version string and the tests that pin it.
6. The functions are pure: no clock, no storage, no network, no randomness.

## 6. Display

A read-only card in the live workspace insights area (built for FR-124). FR-125 adds rows
to the same card, not a new surface. The card is empty ("no data") rather than showing an
even split when there is no speech. In the CPU transcription profile there is no live
decoding, so the card fills after the meeting stops; that behaviour is unchanged.

## 7. Verification

- `tests/liveTalkMetrics.test.mjs` pins every formula and the no-data cases (built for
  FR-124; extended for FR-125).
- Rust tests pin how a stored segment gets its channel: `capture_channel_for_speaker_key`
  and `transcript_view`, including a routed-source key and a missing key.
- AC-113: the card is checked once in an installed build. Not done yet.

## 8. Open questions for the owner

| ID | Question |
| --- | --- |
| Q1 | Speech rate in characters per minute (proposed), or in syllables (needs a Thai syllable splitter and fixtures)? |
| Q2 | Approve FR-125 (speech rate and silence) to be built as `talk-metrics/2`? |
| Q3 | Approve FR-124, BR-109 and this specification so they can be marked `approved`? |

Nudges are a separate design (S4) and are not decided here.

## Version diff

| Version | Change |
| --- | --- |
| 0.1.0 | First written, after FR-124 was already built, so the contract exists beside the code. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0 | 2026-12-08 | candidate | Talk metrics contract: built metrics, proposed rate and silence, rules, owner questions. | pending | Claude |
