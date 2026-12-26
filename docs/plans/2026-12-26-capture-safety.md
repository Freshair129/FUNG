---
title: "Capture safety: sleep, close, disk space and long exports (plan)"
status: candidate
date: 2026-12-26
owner: Lead (agent-authored; owner asked to start the work on 2026-12-26)
---

# Capture safety: sleep, close, disk space and long exports

Implements CAP-01 to CAP-04 of the long-term roadmap candidate. The goal is that a recording is not lost or cut short because the PC slept, the window was closed, the disk filled up, or the meeting was too long to export.

## What the code does today (read, not run)

- Nothing asks Windows to stay awake while recording. Idle sleep cuts the meeting.
- Closing the main window during a recording stops it without asking. A running background job holds the close (#129), a recording does not. The tray icon has no menu, so there is no separate tray quit.
- Only legacy live capture (`live_meeting.rs`) checks free disk space. Routed capture, file/URL/Zoom/web import and export do not.
- Audio export refuses when the source files of **all** channels add up to more than 512 MiB. Two 48 kHz mono channels reach that at about 46 minutes. The legacy path also holds a whole channel in memory.

## CAP-01 Keep the PC awake while recording

- New `power_guard.rs`: `AwakeHold` owns a Windows power request (`PowerCreateRequest`, system-required plus execution-required). Dropping it clears the request; Windows clears it if the process dies.
- `NativeCaptureGuard` (`recording_review.rs`) owns the hold, because both capture engines are admitted through it. Taken when a capture is admitted, dropped when its audio is final (`mark_audio_final`) or the admission is released.
- Failure to get the hold never blocks a recording.
- Not covered: closing the lid, the power button, a manual Sleep, and Modern Standby on battery, where Windows may end the request.

## CAP-02 Ask before closing while recording

- A new `recording_close_decision` runs before `main_close_decision`. Starting or active: ask with a native dialog. Stopping: wait with the existing closing notice.
- "Stop and close": stop taking new background jobs, stop the capture with the window still open, wait until it is final, then close through the existing path. Jobs queued by the stop stay in the ledger and run on the next launch.
- "Keep recording": nothing changes, including the job queue.
- "Close now" in the notice still skips the wait.
- The close button inside the app already had its own guard. For closing the app it offers only "stay" and "stop and close".
- Not covered: Windows sign-out and shutdown.

## CAP-03 One disk-space guard

- New `disk_guard.rs` owns the thresholds, the free-space query and the wording. An unknown answer is never treated as full.
- Recording (both engines): refuse to start under 2 GiB, warn once under 1 GiB, stop cleanly under 256 MiB with the audio kept.
- Import, URL import, Zoom import, web upload and export: refuse when the known size plus 256 MiB does not fit. Transfers of unknown size are re-checked while they run. Finishing under 1 GiB adds a warning to the job's event trail.

## CAP-04 Remove the 512 MiB export cap

- Reproduce with a 60-minute two-channel fixture before the change.
- Copy chunk PCM straight to the staged WAV instead of collecting samples in memory. Custody, gap, checksum and snapshot checks stay.
- The limit becomes free disk space plus the WAV format's own 4 GiB per file.
- Routed export also revalidated the whole source ledger for every two-second chunk. One validation of an hour of three sources (5,400 chunks) takes 0.46 s, so the export would have spent about 40 minutes on it. `open_verified_chunk` now compares the storage frontier instead: the manifest was validated at that frontier and every commit moves it. Playback and transcription of routed recordings use the same function.
- Accept with a 3-hour two-channel legacy fixture and a 1-hour three-source routed fixture.
- Known limit left in place: the routed manifest may hold 8 MiB of metadata, which a much longer three-source meeting can exceed. The exact length has not been measured.

## Verification

Results on 2026-12-26: the 60-minute two-channel fixture failed before the change with "audio source exceeds 512 MiB byte ceiling". After it, the 60-minute and 3-hour two-channel fixtures and the 1-hour three-source fixture export with every checked chunk in place. They are `#[ignore]` tests in `audio_export.rs` because they write gigabytes.

Unit tests for each item, then the full Rust suite, clippy, fmt and the recording-output tests. Real-device evidence is separate and is not claimed by unit tests.

App run on 2026-12-26 (debug build, Windows 11, isolated profile, audio read back from disk):

| Check | Seen |
| --- | --- |
| Power request | 0 held when idle, 1 while recording, 0 after stop. Counted from the process handle table, checked against a request made by the probe itself |
| Alt+F4 while recording | The question appears; a second Alt+F4 adds no second one |
| "Keep recording" | Recording goes on with no gap in the timer |
| "Stop and close" | App exits in 3 to 4 s. 86.4 s of audio on disk, matching the timer; listed as completed after reopening |
| Close button in the app | The existing in-app guard asks first; "stop and close" there exits without a second question |
| Per-app recording, "stop and close" | 25.2 s microphone and 25.2 s app audio; the 440 Hz test tone reads back as 440 Hz |

The run showed that the in-app guard offered "keep recording and leave" for closing the app, which cannot keep recording. That choice is now left out when the destination is closing the app.

Not run: a PC actually reaching idle sleep (this one never sleeps on AC), the dedicated-device-per-app mode (routed engine), and disk-space refusals in the app. The microphones carried no signal, so real speech was not part of this run. The question's default button is "stop and close"; the dialog library cannot make "keep recording" the default without also making Esc stop the recording.
