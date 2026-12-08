---
version: "0.1.0"
created_at: "2026-12-08"
last_update: "2026-12-08"
status: "candidate"
superseded_by: null
attributes:
  domain: "transcription"
  doc_type: "decision"
  scope: "OpenThai Edge as the default live transcription engine for Thai meetings"
  language: "English"
decision:
  status: candidate
  source: "Project owner statements in chat on 2026-12-08: make OpenThai Edge the main engine; FUNG has no revenue and is far below the USD 10 million licence threshold"
---

# Decision Record — OpenThai Edge is the default live engine for Thai meetings

## Document control

| Field | Value |
|---|---|
| Decision owner | Project owner |
| Status | `candidate`: recorded from the owner's chat statement; not a formal approval |
| Date | 2026-12-08 |
| Related specification | [Local summary model download specification](../specs/2026-12-07-local-summary-model-download-spec.md) (evidence in sections 5.3 and 5.4; on PR #188) |
| Implementation | PR #194 (engine, opt-in profile) and the PR that carries this record (default selection) |

## Decision

For a live meeting whose language is Thai, the desktop app uses the OpenThai Edge
engine (ONNX, CPU only) when its model is staged. In every other case it keeps the
Whisper turbo default. An explicit `FUNG_WHISPER_MODEL_PROFILE` always wins.

Batch transcription of imported files is not changed: it has no language input and
Whisper detects language, so it keeps its current default.

## Reasons

- On 300 labeled far-field and close-mic clips, OpenThai Edge cut into 4 s pieces
  gave CER 32.4, against 52.8 for the Whisper turbo live worker.
- It runs on the CPU at about 0.06 s per 4 s chunk, so it never takes video memory
  from a summary model. Whisper turbo needs about 2.1 GB of video memory for live
  use and does not keep up on the CPU.
- On the owner's recording it produced text for every piece and showed no sign of
  invented text; no human transcript exists, so real-speech accuracy is unmeasured.

## Constraints and known gaps

- OpenThai Edge is Thai only and has no language detection, so the default applies
  only when the meeting language is `th`.
- No diarization and no punctuation.
- Licence: OpenThai Community License 1.0. Free commercial use while the whole group
  (FUNG and its affiliates) earns USD 10 million a year or less. The owner stated
  FUNG has no revenue. Obligations that remain: ship LICENSE and NOTICE with the
  model; every recipient receives the model under that licence, so a recipient that
  is a Large Enterprise needs its own Enterprise License for commercial use; if the
  group passes the threshold, obtain an Enterprise License or stop within 90 days;
  do not use the names OpenThai or iApp to suggest endorsement. The owner has not yet
  confirmed that no affiliate revenue counts, nor the plan for large customers.
- The installer must stage the model (`scripts/stage_openthai_edge.ps1`); without it
  the app falls back to Whisper turbo.
- Accuracy figures come from a read meeting-room corpus (LOTUSDIS) whose licence has
  not been checked. The CPU-only laptop case is not tested.

## Revisit when

The owner records an approval, a human-labeled sample of the owner's real meetings
exists, or the group revenue approaches the licence threshold.
