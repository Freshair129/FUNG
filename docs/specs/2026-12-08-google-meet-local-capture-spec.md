---
version: "0.1.1"
created_at: "2026-12-08"
last_update: "2026-12-08"
status: "candidate"
superseded_by: null
attributes:
  domain: "meeting-platform-adapters"
  doc_type: "specification"
  scope: "PROPOSAL ONLY — Google Meet support through local capture (no bot, no cloud vendor). No code until the owner answers §8."
  language: "English"
---

# FUNG Desktop — Google Meet through local capture

## 1. Status

Proposal for owner review; it authorizes no code, account, vendor or meeting access. Owner
direction in chat on 2026-12-08 (candidate, not an approval): do **local capture first**. This
narrows the [Google Meet API-first ADR](../decisions/2026-09-21-google-meet-agent-api-strategy.md),
which stays `candidate`: its managed-bot route (Recall.ai) and official Media API route are
**not started** here, and nothing in this spec supplies Meet chat posting or spoken replies.

## 2. What "connect to Google Meet" means in this slice

FUNG already records a meeting from the microphone and system audio and transcribes it live
(`live_meeting.rs`, channels `mic` and `system`). A Meet call in a browser or the Meet app is
audible on the system channel. This slice adds only the Meet-aware parts around that capture:

| Piece | Behaviour |
|---|---|
| Meeting link | The user pastes or types a `meet.google.com/xxx-xxxx-xxx` link when starting a live meeting. The app stores it as the meeting's source and shows a "Google Meet" badge. It is validated by shape only; FUNG never opens, joins or contacts the link. |
| Source label | Segments from the system channel are labelled "Meet (system audio)" and the mic channel "You". These are capture channels, not identified people (same rule as [talk metrics](2026-12-08-live-talk-metrics-spec.md)). |
| Capture preflight | Before start, the app checks that a system-audio source exists and reports the result in plain words. It does not control the Meet app. |
| Consent reminder | The start screen reminds the user to tell participants the meeting is being transcribed. Wording owned by the owner (Q2). |
| Export | The Meet link and date are written to the meeting record and export header. |

## 3. Out of scope (stays in the ADR, unbuilt)

Bot joining a call, Meet chat read or send, per-participant audio or names from Google, spoken
replies, calendar access, Google OAuth, any cloud vendor. No credential is requested or stored.

## 4. Privacy and security invariants

1. No network request is made for this feature; the link is text stored locally.
2. No Google account, token or scope is used.
3. The link is treated as personal data: stored with the meeting, removed with it, and omitted
   from logs.
4. Capture continues to follow the existing consent and indicator behaviour of live capture.

## 5. Known limits (to show the user)

Per-person names are unavailable: everyone on the call shares the system channel. Echo from a
speaker into the microphone can duplicate speech on both channels. Participants who speak
while the user is muted in Meet still appear on the system channel only. These match the
channel-not-speaker caveat already documented in the talk-metrics spec.

## 6. Verification

Unit tests: link shape validation (accepts the documented code format, rejects look-alike
hosts and extra schemes); stored link round-trips and is deleted with the meeting; segments
carry the new labels; no network call is made (egress register unchanged and its test
passes). Manual gate: a real two-person Meet call, owner present, reporting counts and timings
only, with consent from every participant.

## 7. Owner questions

| # | Question | Default if unanswered |
|---|---|---|
| Q1 | Is a pasted link plus labels enough for "connect", or is joining the call expected? | Answered 2026-12-08 in chat (candidate, not an approval): link plus labels for this phase. Joining the call is out of this phase. |
| Q2 | Who writes the participant-consent reminder? | Answered 2026-12-08 in chat (candidate): follow the recommended default, the owner writes it. |
| Q3 | Should the browser tab title or URL be read to fill the link automatically? | Answered 2026-12-08 in chat (candidate): follow the recommended default, no. |
| Q4 | Do per-person names remain a later phase? | Answered 2026-12-08 in chat (candidate): yes, later phase, and the owner chose to derive speakers from a screen recording instead of a bot or Media API. See §9. |

## 8. Acceptance criteria

Starting a live meeting with a Meet link shows the badge and labels, records and transcribes as
today, stores the link with the meeting, makes no network call, and the export header carries
the link and date.

## 9. Later phase (proposal): speaker names from a screen recording

Owner direction 2026-12-08 in chat (candidate, not an approval): separate speakers using a
recording of the screen. Nothing in this section is built or approved; it needs its own
approved design before code. It replaces the bot and Media API routes of the ADR for names.

**Idea.** While the system channel is transcribed as today, the user also lets FUNG capture the
Meet window. A local step reads, for each moment, which tile is highlighted as the active speaker
and the display name shown on it, and writes only `(time, display name, confidence)` rows. The
transcript segments on the system channel that overlap those rows get a "name from screen"
label, shown with a source badge, never as a confirmed person.

**Why it can work.** Meet marks the active speaker and shows names on tiles. **Why it can fail:**
layouts vary and tiles can be hidden, pinned or replaced by screen share; names are display names
the participant chose; several people on one device share one tile; the highlight lags speech;
and a detector tuned on one layout may fail on another. Accuracy must be measured on real
meetings before any label is shown as more than a hint, and a low-confidence span stays
"unknown".

**Privacy and security invariants.**
1. Frames are processed locally and discarded; no video file is written unless the owner
   approves it (Q5). Only the derived rows are stored, with the meeting, and removed with it.
2. Frames show other people's faces, names and shared content: capture needs the operating
   system's screen-capture permission, a visible recording indicator, and the participant-consent
   reminder of Q2 extended to say the screen is captured.
3. No frame leaves the machine; no cloud vision service; no network call.
4. The capture region is chosen by the user (the Meet window), not the whole desktop.
5. Compute shares the GPU with the summary model (4 to 8 GB target); the step must be able to
   run at a low frame rate and on the CPU, and must not starve live transcription.

**Prior record.** `CALLMD_ARCHITECTURE_COMPARISON.md` lists screen capture as deferred, so this is
a new scope decision, not a revival of an approved item.

**Owner questions for this phase.**

| # | Question | Default if unanswered |
|---|---|---|
| Q5 | May the screen recording itself be saved, or only the derived name rows? | Answered 2026-12-08 in chat (candidate): follow the recommended default. Default: Rows only. |
| Q6 | Is a hint-level label ("name from screen, unverified") acceptable, or must accuracy reach a stated rate first? | Answered 2026-12-08 in chat (candidate): follow the recommended default. Default: Hint with badge; rate to be set after a measurement on consented meetings. |
| Q7 | Who writes the screen-capture consent wording? | Answered 2026-12-08 in chat (candidate): follow the recommended default. Default: Owner. |
| Q8 | Which layouts must work first (grid, speaker view, screen share)? | Answered 2026-12-08 in chat (candidate): follow the recommended default. Default: Grid and speaker view. |

## Version Diff

| Version | Change |
| --- | --- |
| 0.1.0 | First proposal. |
| 0.1.1 | Q1 to Q8 answered in chat (candidate); added §9 screen-recording speaker names. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0 | 2026-12-08 | candidate | Meet local-capture slice for owner review; no code authorized. | pending | Claude |
| 0.1.1 | 2026-12-08 | candidate | Owner chat answers to Q1-Q8 recorded; screen-recording speaker-name phase proposed (§9). | pending | Claude |
