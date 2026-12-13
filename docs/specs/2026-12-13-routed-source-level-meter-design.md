---
version: "0.1.0"
created_at: "2026-12-13"
last_update: "2026-12-13"
status: "candidate"
superseded_by: null
attributes:
  domain: "routed-capture"
  doc_type: "design"
  scope: "B-32 — live level meter for routed capture sources (native telemetry event plus Live workspace meter)"
  language: "English"
---

# Routed source level meter (B-32)

## 1. Problem

The Live workspace shows a mic/system waveform only for the legacy two-channel
capture (`live-audio-level`, computed in `live_meeting.rs`). Routed capture
(`routed_*.rs`) shows text status only, so a person cannot see whether a routed
endpoint or microphone is actually carrying sound. The routed E3 plan (step 8)
deferred this because native status exposed no levels.

## 2. What exists (read 2026-12-13)

| Piece | Where | Note |
|---|---|---|
| Legacy level event | `live_meeting.rs` `level_percent_from_i16`, `waveform_peaks_from_i16`; event `live-audio-level` `{recordingId, channel: mic\|system, levelPercent, waveform[24]}`, at most every 100 ms | Channel enum cannot name routed sources. Left untouched. |
| Legacy UI | `LiveWorkspace.tsx` `LiveChannelWaveform` (`role="meter"`), history in `waveformHistory` | Reused as visual reference only. |
| Routed PCM path | `routed_capture.rs` source worker → `CaptureSourceWriter::try_push_recoverable` (mono PCM16 at 48 kHz) | Single choke point where accepted PCM exists. |
| Routed status | `capture_route_status`, polled at 1 Hz | Too slow for a meter; stays text-only. |
| Coordinator loop | `routed_capture.rs` guard loop, `GUARD_INTERVAL` = 100 ms | Already samples per-source writer progress at 10 Hz. |

## 3. Design

1. **Measure at the writer.** `routed_level.rs` holds `SourceLevelMeter`
   (lock-free atomics: window peak, window sum of squares, window frames).
   `CaptureSourceWriter::try_push_recoverable` records a packet only after it
   was accepted into the bounded queue. Cost is one pass over the packet; no
   lock, no allocation, no copy of audio.
2. **Drain at 10 Hz.** The coordinator guard loop calls
   `take_window()` per source (swap-to-zero), so every sample is counted in
   exactly one window. A window with no packets reports `0 / 0` (silence), which
   is also what a stalled source looks like; the existing `ready` and
   `firstFailure` text remains the authority for failures.
3. **Event.** One event per tick for the whole recording:
   `capture-route-level`
   ```json
   { "recordingId": "…", "sources": [
       { "sourceId": "…", "peakPercent": 0..100, "rmsPercent": 0..100 } ] }
   ```
   Integers only. Percent = linear amplitude × 100 (same scale as the legacy
   `levelPercent`, so the two meters agree). At most 2 routes plus the
   microphone, so at most 3 entries.
4. **Emit path.** `start` keeps its signature; `start_with_level_sink` takes an
   optional `Arc<dyn Fn(RoutedLevelEvent) + Send + Sync>`. The Tauri command
   passes a closure that calls `AppHandle::emit`. Tests pass `None` or a
   collecting closure. The sink is invoked from the coordinator thread and
   never blocks capture (emit is fire-and-forget; errors ignored).
5. **UI.** `src/lib/routedLevels.ts` (pure): parse and clamp the event,
   keep a short peak-hold, map a source to `{ fillPercent, label, ariaText }`,
   and mark a level stale after 1.5 s without an event. `LiveWorkspace.tsx`
   renders one bar per source in the existing routed status block with
   `role="meter"`, `aria-valuenow`, and a Thai text alternative such as
   `ระดับเสียง ปานกลาง` (levels bucketed: ไม่มีเสียง / เบา / ปานกลาง / ดัง /
   ใกล้แตก). Reduced-motion: no CSS transition. The meter is decorative on top
   of the existing status text, never the only carrier of state.
6. **Subscribe only while recording.** The listener is registered when a routed
   recording is active and removed on stop/unmount; values reset to null.

## 4. Privacy and safety

- Only two integers per source per 100 ms leave the capture path. No samples,
  no waveform bins, no spectral data, so speech content cannot be reconstructed
  from the event (10 Hz amplitude envelope of a mono mix).
- The event carries no device names or labels; the UI joins `sourceId` to the
  label it already holds.
- Capture custody is unchanged: the meter reads the same accepted packet that
  the writer persists; a meter failure cannot reject, delay or reorder audio
  (atomics only, emit is outside the writer thread).
- **Owner decision flag (not blocking):** a 10 Hz amplitude envelope is a mild
  side channel. If the owner wants no level data from routed sources at all,
  disable by passing `None` for the sink. The default here is on, matching the
  legacy mic/system meter which already emits 24-bin waveforms.

## 5. Non-goals

- No per-route waveform history or spectrogram (peak/RMS bar only).
- No change to `live-audio-level` or the legacy meter.
- No level data in stored status, exports or the Archive.
- No clipping detection policy beyond the "ใกล้แตก" label at ≥ 98 % peak.

## 6. Acceptance

- Rust: silence → 0/0; full scale → 100/100; half scale ≈ 50; mixed windows;
  `take_window` resets; a rejected packet is not counted; event contains one
  entry per source and only integers.
- TS: clamping, stale handling, bucket labels, aria text, peak hold decay.
- Not verifiable without a running Windows app with real endpoints:
  actual emission rate, CPU cost, meter appearance, screen-reader output.
  Recorded as unverified in the PR.
