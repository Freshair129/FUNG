---
version: "0.1.0"
created_at: "2026-12-08"
last_update: "2026-12-08"
status: "candidate"
superseded_by: null
attributes:
  domain: "meeting-intelligence"
  doc_type: "specification"
  scope: "PROPOSAL ONLY — neutral, opt-in, dismissible live nudges built on the talk metrics (slice S4). No code until the owner approves."
  language: "English"
---

# FUNG Desktop — Live nudges (slice S4): design proposal

## 1. Status

Proposal for owner review. **Nothing here is approved and no code is to be written** until
the owner answers §8 and approves a version of this file. It depends on slice S3
([talk metrics contract](2026-12-08-live-talk-metrics-spec.md)) and on open decision OQ-03
of [`CALLMD_ARCHITECTURE_COMPARISON.md`](../Desktop/CALLMD_ARCHITECTURE_COMPARISON.md)
("nudge cards in V1, or metrics read-only first?"). The comparison document also asks for
UX and legal approval before S4.

## 2. What a nudge is, and the cheapest alternative

A nudge is a short on-screen note that a measured pattern has been seen ("microphone has had
most of the talk time for the last 10 minutes"). It never tells a person what to do and it
never leaves the machine.

The cheaper alternative is to ship no nudges: the S3 card already shows the same numbers
whenever a person looks at it. Nudges only add value if people do not look. That is the
first question for the owner (§8 Q1), and "no nudges in V1" is a valid answer that closes S4.

## 3. Rules the design keeps

1. Off by default; turned on per meeting by the person, never by a transcript word, a model
   or a setting that ships on.
2. Every nudge is computed by a pure function over S3 numbers, shows which numbers and which
   window it used, and names the formula version. No language model, no hidden score.
3. Neutral wording, no sales or coaching vocabulary, no judgement of a person; channel is
   not speaker (same rule as S3).
4. At most one visible nudge at a time, a minimum gap between nudges, and a per-rule cap per
   meeting. A dismissed rule stays quiet for the rest of the meeting.
5. Dismissible with one action, keyboard reachable, text-labelled (not colour only).
6. Nothing is stored beyond the meeting except an optional local event "nudge shown, nudge
   dismissed" for troubleshooting, which the person can turn off.
7. Capture and transcript never wait on a nudge.

## 4. Candidate rules (not final; each needs a data check first)

| Rule | Plain-language trigger | Inputs | Open point |
| --- | --- | --- | --- |
| Talk share | One channel has had more than X% of talk time over the last N minutes, with at least M minutes of speech in the window | `micShare`, window talk time | Windows and X are product choices; S3 defines none, and there is no "ideal" band |
| Long stretch | One channel has spoken without a pause over P seconds | `longestStretchMs` over a window, same pause rule as S3 | Current S3 measure is whole-recording, so a windowed version is new work |
| Silence | No transcribed speech on either channel for Q seconds | `silence` over a window | Cannot tell silence from missed speech; CPU profile has no live segments at all |

Dropped on purpose, with the reason:

- Speech-rate nudges: the rate is in characters, not words, and has no agreed healthy range.
- Question-count nudges: counting a `?` depends on the transcriber writing one; Thai output
  has not been checked.
- A "next steps" reminder at fixed minutes: timing by the clock, not by the conversation.
- Any combined or 0 to 100 figure.

## 5. Behaviour to avoid, from the Call.md study (traps, not copied code)

Call.md code status (candidate, from owner chat 2026-12-08, not an approval record): nothing
from Call.md is copied. Its repository has no licence file, so this design and any code are
written natively from the formulas and traps listed here.

- A suppressed high-priority nudge must not block lower ones; priority is only an ordering
  for which one to show.
- A rule must not depend on being checked at an exact moment; evaluate on every metrics
  update and decide from timestamps, so a different update rate cannot skip it.
- A cooldown of zero must be a valid setting; defaults must not be applied with `||`.
- No result shown as 50/50 when there is no data.
- The enabled switch must actually switch it off.

## 6. Where it would sit (for the design, not a commitment)

The agent state machine already has a bounded proactive mode with topic allow-lists and a
context cooldown (`meeting_agent.rs`), but it is built for cited model drafts and delivery
approval. Nudges are not agent drafts, so the first option is a small separate module and
card beside the S3 card, with the policy values (on/off, minimum gap, caps) held in one
place that tests can set directly. Reusing the agent's cooldown is an alternative if the
owner wants one place for all proactive behaviour. Decide in §8 Q4.

## 7. Verification the design requires

Negative tests first: nothing is shown while off; a dismissed rule stays quiet; the gap and
caps hold under rapid updates; no nudge appears with no data, with an unknown channel
present, or on the CPU profile before segments exist; copy contains none of a list of banned
words. Then a fixture of Thai and mixed-language meetings for the false-positive rate of each
rule, with a threshold the owner approves, before any rule ships.

## 8. Questions for the owner

| ID | Question |
| --- | --- |
| Q1 | Do nudges exist in V1 at all, or is the S3 card enough (OQ-03)? |
| Q2 | If yes, which of the three rules in §4 (any, one, all)? |
| Q3 | Who gives the UX and legal approval the comparison document asks for? |
| Q4 | New small module, or reuse the agent's proactive mode and cooldown? |
| Q5 | Is a local "nudge shown or dismissed" event acceptable, and on by default or off? |

## Version diff

| Version | Change |
| --- | --- |
| 0.1.0 | First proposal. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0 | 2026-12-08 | candidate | Nudge design proposal for owner review; no code authorized. | pending | Claude |
