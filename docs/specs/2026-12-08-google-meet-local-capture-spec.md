---
version: "0.1.0"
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
| Q1 | Is a pasted link plus labels enough for "connect", or is joining the call expected? | Link plus labels |
| Q2 | Who writes the participant-consent reminder? | Owner |
| Q3 | Should the browser tab title or URL be read to fill the link automatically? | No |
| Q4 | Do per-person names (needs the ADR's managed bot or Media API) remain a later phase? | Yes |

## 8. Acceptance criteria

Starting a live meeting with a Meet link shows the badge and labels, records and transcribes as
today, stores the link with the meeting, makes no network call, and the export header carries
the link and date.

## Version Diff

| Version | Change |
| --- | --- |
| 0.1.0 | First proposal. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0 | 2026-12-08 | candidate | Meet local-capture slice for owner review; no code authorized. | pending | Claude |
