---
version: "0.1.2b"
created_at: "2026-12-06,Claude"
last_update: "2026-12-07,Claude"
status: "candidate"
superseded_by: null
attributes:
  domain: "local-first-audio-ai"
  doc_type: "specification"
  scope: "OpenThai2.1 ASR Edge as an opt-in CPU-friendly Thai batch transcription candidate"
  language: "English"
---

# OpenThai2.1 ASR Edge — opt-in candidate lane

## 1. Classification

| Field | Value |
| --- | --- |
| Complexity | C-2 — Documentation-Driven Implementation |
| Risk | HIGH — third-party model with a revenue-gated license, a new isolated runtime, a model download from the internet, and a new transcript source |
| Approval state | **Draft. Not approved.** Nothing here is built. Owner answers to §9 are needed before any implementation |
| Parent contracts | [Whisper model profiles](2026-09-21-whisper-model-profiles.md), [Thai ASR model-selection qualification](2026-09-30-thai-asr-model-selection-qualification.md), [Python runtime remediation](2026-10-01-python-runtime-dependabot-remediation.md), [Egress register](../appendices/E-egress-register.md) |
| Pattern followed | The Qwen and Biodatlab candidate lanes: separate runtime root, manifest, fail-closed readiness, never the default |

This spec proposes a lane. It does not claim that the model is more accurate than
Whisper for FUNG's recordings. All accuracy figures below are the publisher's own.

## 2. Why consider it

FUNG's operational Thai route is Whisper `large-v3-turbo` (CUDA) with `medium` on CPU
int8. A CPU-only machine today gets `medium`, which is slow and is not in the installer.
The publisher states a 33M-parameter model, 133 MB (`.nemo`) or about 141 MB (ONNX TDT
head), about 0.5 GB RAM, running on CPU through ONNX Runtime without PyTorch, at
well above real time (their figure: 60 minutes in 20.6 s on an M3 Max, ONNX TDT).

It is also Thai-only. It has no language-detection step, which is relevant to
[#125](https://github.com/Freshair129/FUNG/issues/125) (foreign-language text hallucinated
under auto language detection). That is a reason to test it, not a claim that it fixes #125.

## 3. Facts from the model card (read 2026-12-06)

Source: the model card, README, LICENSE and file tree at
`huggingface.co/iapp/OpenThai2.1-ASR-Edge-20261205`. NOTICE, `transcribe.py` and
`onnx/edge_onnx.py` were read on 2026-12-06 by a read-only agent (see §3.1). The
benchmark folder and the linked paper were **not read**.

| Item | What the card says |
| --- | --- |
| Architecture | FastConformer encoder (16 layers, 256 wide), TDT and CTC heads, 33.14M parameters, trained from random weights with NeMo |
| Formats | `.nemo` 133 MB; ONNX: encoder 115 MB plus TDT decoder 26 MB, or one CTC graph of 117 MB. No GGUF |
| Input | 16 kHz mono, 80 log-mel bands; "any length when cut at pauses"; examples cut pieces of up to 300 s (default) or 28 s |
| Output | Thai text with **no punctuation, no timestamps, no speaker labels, no custom vocabulary**; numbers written as Thai words; hesitations often dropped; English in Latin letters, spelling not always right |
| Streaming / VAD | Not streaming. "There is no speech detector in the model." Very short or unclear audio can come back empty or wrong |
| Languages | Thai (Central Thai and Isan trained; other dialects not tested) |
| Training data | About 4,500 h: GigaSpeech 2 Thai (labels from three recognisers), 1,569 h human-transcribed Thai, YouTube lectures and other audio labelled by a third-party commercial recogniser, 86 h LOTUSDIS meetings (train split), Typhoon Isan, FLEURS train |
| Runtime tested | NeMo commit `cf724ac` (3.1.0) on CPU, Linux and macOS; ONNX path needs `onnxruntime`, `sentencepiece`, `soundfile`, `numpy` |
| Speed (publisher) | Xeon 8468, 8 threads: TDT 110x real time, CTC 185x; M3 Max ONNX TDT 175x (60 min in 20.6 s); CTC head about 1.7x faster and slightly less accurate |

Publisher CER, in percent, lower is better, own decode of both models, greedy decoding:

| Test set | OpenThai2.1 Edge | Typhoon ASR Edge |
| --- | --- | --- |
| FLEURS Thai (read) | 7.21 | 8.49 |
| Isan | 5.58 | 16.78 |
| TVSpeech | 8.06 | 8.39 (not a clear win) |
| GigaSpeech 2 test | 12.60 | 13.73 |
| LOTUSDIS, three near mics | 21.17 | 30.55 |
| LOTUSDIS, two far mics | 56.19 | 74.02 |
| Weighted average, six groups | 16.45 | 22.70 |

The card states its own caveats: it is not leaderboard output; the training data
differs between models; one test set overlaps Typhoon's training data; lecture numbers
"favour our model" because references come from the recogniser used to label training;
and with microphones metres away "more than half the characters are wrong".

**No comparison with Whisper (any size) appears on the card.** That comparison is
exactly what this spec asks for in §7.

### 3.1 Findings from NOTICE, `edge_onnx.py` and `transcribe.py` (read 2026-12-06)

Read by a read-only agent; its report is model output and a human or the lead reviewer
must still re-read `edge_onnx.py` before the FUNG runner is written. No weights were
downloaded.

- **NOTICE:** copyright iApp Technology Co., Ltd., OpenThai Community License 1.0.
  Trained from random weights (no third-party base model). Third-party parts under their
  own licenses: NVIDIA NeMo (Apache 2.0, not redistributed), SentencePiece (Apache 2.0,
  tokenizer ships as `onnx/tokenizer.model`), ONNX Runtime (MIT, not redistributed).
  FUNG must ship the NOTICE beside the model files (§10 item 10).
- **`edge_onnx.py`:** no network calls, no subprocess, `exec`, `eval` or pickle; `np.load`
  uses defaults. Pure CPU ONNX Runtime path with NumPy log-mel features and greedy TDT
  decoding. Needs `numpy`, `onnxruntime`, `sentencepiece`, `soundfile`, plus `librosa`
  only to resample (FUNG should resample itself and avoid `librosa`).
  - Encoder inputs `audio_signal` (float32 `[1, n_mels, frames]`) and `length` (int64 `[1]`).
  - Decoder-joint inputs `encoder_outputs`, `targets`, `target_length`, `input_states_1/2`.
  - Features: pre-emphasis, centered STFT, mel filterbank from `onnx/frontend.npz`,
    per-feature mean/std normalisation; hyper-parameters in `onnx/meta.json`.
  - Splits audio longer than 300 s at pauses (`--max-piece-s`).
- **`transcribe.py`:** NeMo path, needs `torch` and `nemo`; downloads from the Hub by
  default. **Not used by FUNG.**
- **Still unverified:** the contents of `onnx/` (file names, sizes, `frontend.npz`,
  `meta.json`), the benchmark folder, and the exact shipped ONNX hashes. The file tree
  shows 399 MB in total, so the download must name individual files, not the whole repo.

## 4. License (OpenThai Community License 1.0, 2 December 2026)

Reading of the text, not legal advice. The license has no clause naming desktop or
embedded apps.

| Topic | Terms |
| --- | --- |
| Non-commercial use | Free for everyone |
| Commercial use | Free for any entity that is not a "Large Enterprise" (annual revenue above USD 10,000,000, counting Affiliates; for government and non-profits, the larger of budget or expenditure). A Large Enterprise needs an Enterprise License (`sale@iapp.co.th`) before commercial use |
| Crossing the threshold | 90 days to obtain an Enterprise License or stop commercial use. A Large Enterprise may evaluate for at most 90 days as non-commercial |
| Who is the user | Running the model for one Large Enterprise is that enterprise's commercial use, whoever operates it. Offering your own product to many customers is your use, even if some are Large Enterprises |
| Outputs | Transcripts are unrestricted; iApp claims no rights |
| Redistribution | Allowed in any format if the recipient gets a license copy and the same license (no weakening of §4), keeps all notices including the NOTICE file, and a derivative states that it was changed and says "Built on [Model] by iApp Technology, released under the OpenThai Community License 1.0" |
| Names | No right to use "OpenThai", "Chinda" or "iApp" or logos except for the required statement |
| Other | Patent license, 30-day cure before termination, "AS IS", governed by Thai law |

Consequences for FUNG:

1. The product owner's total revenue, with Affiliates, must stay at or below the
   threshold, or an Enterprise License is needed. **This is an owner fact FUNG cannot
   check.**
2. A customer that is a Large Enterprise and installs FUNG may itself be the commercial
   user under §4.5. Whether that blocks a FUNG user from enabling this model is a
   question for legal review (§9, Q2). The product-side mitigation in §6 is that the
   model is off by default, and the user accepts the license text in the app before the
   first download.
3. The README calls these "open weights, not open source in the OSI sense". Do not call
   the lane open source in product copy.

## 5. Decision (proposed)

Add a **fourth, opt-in, batch-only candidate lane** named `openthai-edge-candidate`.

| Aspect | Proposal |
| --- | --- |
| Where it applies | Post-recording and import transcription jobs only. Live transcription stays on the existing route because the model is not streaming |
| Default | Never. General mode stays `turbo`. The lane is selected only by an explicit setting after readiness passes |
| Not in this spec | Replacing Whisper, changing the General/Detailed mode contract, the live route, mobile, the streaming sibling model, or the paid API |
| Hardware target | CPU-only machines first. A GPU machine keeps `turbo` |

### 5.1 Runtime

An isolated runtime root, following the candidate pattern:

```text
.venv-whisper-openthai-candidate/        # excluded from the Tauri bundle
  Scripts/python.exe                     # own embedded interpreter, own lock
  Lib/site-packages/                     # onnxruntime, numpy, sentencepiece, soundfile (hash-locked)
  models/openthai2.1-asr-edge-20261205/  # ONNX files only
  manifest.json                          # repo, revision, license, file sizes, SHA-256, dependency lock hash
```

- ONNX Runtime only; no PyTorch and no NeMo in the shipped runtime.
- Dependencies are hash-locked and covered by the Dependabot remediation contract.
- Weights only are downloaded. **No Python file from the model repository is downloaded
  or executed.** FUNG writes its own runner (`scripts/transcribe_openthai_edge.py`) after
  a reviewer reads the publisher's `edge_onnx.py` for the graph input/output contract.
  An agent read the file on 2026-12-06 (§3.1); a human or lead re-read is still required
  before the runner is written.
- The worker is invoked directly with its own interpreter, ignores `PYTHONPATH`, loads
  only the local pinned path, and sets offline mode. Same rules as the other candidates.

### 5.2 Output contract and timestamps

The worker must emit the existing `WhisperOutput` shape:
`{language, languageProbability, durationMs, segments[{startMs, endMs, text, confidence}]}`.

The model produces text only, so timing is **ours**:

1. A VAD pass finds speech spans. It must be the same VAD family the current worker uses
   (faster-whisper's bundled Silero VAD parameters) so segment boundaries are comparable.
   The VAD runs in the candidate runtime; adding it is a dependency decision (§9, Q4).
2. Spans are merged into pieces with a hard cap of **30 s** for the default setting.
   The card says larger pieces give better text, so the cap is a measured trade-off, not
   a constant: §7 reports accuracy at caps of 30 s and 120 s and the choice is recorded.
3. Each piece becomes one segment with `startMs`/`endMs` from the VAD span edges.
4. `confidence` is `null`. The model gives no usable no-speech probability, and the
   existing field stays honest instead of being invented.
5. `language` is `"th"`, `languageProbability` is `null`.

Segment-level timing only. No word timestamps are claimed. Features that need word timing
(Thai CTC alignment used by Qwen Detailed) are out of scope.

### 5.3 Text style

The model returns unpunctuated Thai, with numbers spelled out as Thai words. FUNG must
not rewrite this silently, because transcript text is evidence and downstream citations
point at it.

- The segment text is stored exactly as the model returns it, after trimming.
- The job records `textStyle: "openthai-edge/no-punctuation/spelled-numbers"` in its
  provenance so Review and exports can disclose it.
- Whether a display-only normalizer (digits for spoken numbers, spacing) is added is an
  owner decision (§9, Q5). It would never alter the stored segment.

### 5.4 Distribution and consent

- The model is **not** in the installer. The installer stays turbo-only, below the 2 GB
  NSIS and WiX limit.
- Download is opt-in from Settings, with the same shape as the diarization add-on:
  explain what will be downloaded and from where, show the license, require acceptance,
  show progress, allow cancel, verify SHA-256 against the pinned manifest, write
  transactionally, allow removal.
- Download host: `huggingface.co` at a **pinned revision**. This is new internet egress
  and must be registered in the egress register, and the egress test must pin the host
  and path before the feature ships.
- The license acceptance text and any attribution statement shown in the app are
  **owner-approved wording**. Agents draft it; they do not approve it.
- Redistribution notices: the license copy and NOTICE file are stored beside the model
  and shown in Settings → About. A statement "Built on OpenThai2.1 ASR Edge by iApp
  Technology, released under the OpenThai Community License 1.0" appears wherever the
  lane's output is attributed to the model.
- The paid iApp API is **out of scope**. It would upload audio and conflicts with the
  local-first default. If ever wanted, it needs its own BYOM/egress grant and consent.

### 5.5 Readiness and failure behavior

Fail closed, no fallback download, no silent substitution:

- Missing interpreter, dependency mismatch, missing or hash-mismatched model files,
  missing license acceptance, or missing manifest → the lane is unavailable and the
  existing route is untouched. Review shows why in Thai.
- A worker error returns the job as failed with a closed error code. It never retries
  on a different model.
- Empty output for non-silent audio is reported as a warning on the job. It is not
  retried with other parameters.

## 6. Privacy and security invariants

1. Audio never leaves the machine for this lane. The only egress is the one-time weight
   download, on explicit user action.
2. The download fetches weights only. No third-party script is executed.
3. Dependencies are hash-locked and listed in the manifest.
4. The lane writes to the committed projection only through the same path Whisper output
   uses, with provenance fields set. It never edits existing committed or corrected text.
5. The manifest records repository, resolved revision, license name, license-file SHA-256,
   file sizes and SHA-256 digests.
6. Logs contain no transcript text and no audio paths beyond what existing workers log.

## 7. Qualification plan

Nothing is run by this spec. These are the gates. A candidate that fails any gate stays
unavailable.

**Corpus.** Reuse the fixed LOTUSDIS pilot (55 clips, five microphones, same references
as the Qwen gate) for comparability. The pilot has already been used to choose between
models, so any final accuracy claim needs an untouched holdout (the LOTUSDIS test split)
plus **consented FUNG meeting recordings** supplied by the owner. Consent and storage of
recordings follow the existing voice-recording rule: no recording is used without signed
consent.

**Arms.** `openthai-edge` TDT and CTC, `turbo` GPU as the existing baseline, `medium` CPU
int8 as the realistic CPU comparison, and the Qwen candidate for context. All scored by
the same method as the 2026-09-30 gate: LOTUSDIS cleaning, PyThaiNLP `newmm`, Jiwer, and
the existing CER procedure.

| Gate | Pass condition |
| --- | --- |
| G1 Completeness | Exactly one non-blank row per reference id; blank rate on non-silent clips reported |
| G2 Accuracy vs CPU baseline | Aggregate WER and CER strictly lower than `medium` CPU on the holdout, and not worse in any microphone stratum |
| G3 Accuracy vs Turbo | Reported, not required to pass. The lane is for machines without a GPU |
| G4 Far microphone | Far-mic stratum reported separately and shown in the app readiness note if above 50% CER |
| G5 Hallucination | Insertion count reported. Zero foreign-script output on Thai-only clips, including the routed-mic recordings behind #125 |
| G6 Timing | Segment boundaries from the VAD pieces compared with `turbo` segment boundaries on the same clips: median and 95th-percentile absolute offset reported. A threshold is set by the owner (§9, Q6) before the run |
| G7 Piece cap | Accuracy and latency at 30 s and 120 s caps recorded; the chosen cap and reason written down |
| G8 Resources | Peak RAM and real-time factor on the owner's CPU-only machine, one run |
| G9 Worker contract | The production Rust worker loads the model offline and returns valid `WhisperOutput`; a tampered or hash-mismatched model file fails closed |
| G10 Installed check | Download, accept, transcribe, remove, on an installed build in an isolated profile. Done by the owner or under owner session |

The pilot result must record model revision, backend, device, thread count and the
manifest hash. Do not cite the publisher's table as FUNG evidence.

### 7.1 Pilot result (2026-12-07, owner-approved download)

Evidence only; it does not pass any gate by itself and it does not authorize implementation.

**Setup.** A fresh 55-clip holdout (seed 20261207) drawn from the LOTUSDIS test split
(nectec/LOTUSDIS, CC-BY-SA 4.0), not the earlier pilot clips. Scoring: NFC, punctuation
stripped, PyThaiNLP `newmm` words for WER, characters for CER, Jiwer. All three arms
read the same clips and references. The harness lives outside the repository and is not
part of this change.

| Arm | Device | WER % | CER % |
| --- | --- | ---: | ---: |
| Whisper large-v3-turbo (faster-whisper, int8, `vad_filter=True`) | CPU | 65.3 | 53.4 |
| Qwen3-ASR-1.7B (`-hf`, ASR text only) | GPU | 46.2 | 38.6 |
| OpenThai2.1 ASR Edge (ONNX Runtime, greedy TDT) | CPU | 39.2 | 34.8 |

OpenThai per microphone (WER / CER %): `con123` 25.0 / 22.2, `lav123` 24.2 / 23.2,
`jbl` 28.5 / 26.7, `bt3m` 63.5 / 54.0, `bt10m` 55.0 / 48.0. Speed: 224.5 s of audio in
4.8 s on CPU (about 47x real time). No blank outputs.

**Caveats, all binding.**

- OpenThai reports training on the LOTUSDIS train split, so this holdout favours it.
  Qwen and Whisper did not train on it. The comparison is not like for like.
- References spell numbers as Thai words and OpenThai does the same, which helps it.
- Whisper turbo ran on CPU int8 because CUDA 12 runtime DLLs are not staged on the test
  machine; this is the installer default path, not the best Whisper case.
- Qwen ran ASR text only. Its timestamp alignment still fails closed on U+0E46 (ๆ).
- G2, G5, G6 to G10 are not evaluated. Real consented FUNG recordings (Q7) are still
  required before any accuracy claim.

**Downloaded files (SHA-256, repository revision 783ff111a86527de0997a4ab9293a4b5fec84096).**

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `onnx/encoder.onnx` | 115,283,854 | `8a0ea0e3d1b840b69cbc2feeabbf00e11a7c15ca9acc5928b88788cdaa7917e1` |
| `onnx/decoder_joint.onnx` | 25,941,828 | `e6639872668e2707c9af28f59abca759940e5b5d308972df3fa077d25456c9e2` |
| `onnx/tokenizer.model` | 41,929 | `c822212df292d1f21ed12733a45e5c6dc646e9cb566026f88f47ec7827b6f3a6` |
| `onnx/frontend.npz` | 84,342 | `905b756e42cb3209653588a3f2a35e0f54e7382dfc37c81154526c905742020a` |

`LICENSE`, `NOTICE` and `meta.json` hashes are not recorded here; add them before any pin
is written.

## 8. Scope

**In scope**

- Isolated ONNX runtime and manifest; our own runner emitting `WhisperOutput`.
- VAD-based segment timing and the 30 s default piece cap.
- Settings flow to download, accept the license, verify, remove.
- Readiness, fail-closed errors, provenance fields (`model`, `revision`, `textStyle`).
- Egress register entry and pinning test.
- The qualification harness additions needed for §7.

**Out of scope**

- Live or streaming transcription; the streaming sibling model.
- Replacing turbo or changing default routing.
- The paid API.
- Word timestamps, speaker labels, punctuation restoration, custom vocabulary.
- Mobile, FUNGWIRE delegation of this lane, installer bundling.
- Cloud use of any kind.

## 9. Open questions for the owner

| # | Question | Recommendation |
| --- | --- | --- |
| Q1 | Does the product owner's annual revenue, including Affiliates, stay at or below USD 10,000,000, and is that expected to hold? If not, is an Enterprise License wanted? | **Answered 2026-12-06: owner replied "ผ่าน" (pass).** No figure was stated; re-check if the business changes |
| Q2 | Is it acceptable that a Large Enterprise customer may need its own license for this lane (§4.5)? Should legal review this before release? | **Answered 2026-12-06: owner replied "ผ่าน" (pass).** Legal review before any public release is still recommended; the owner did not say it is waived |
| Q3 | Approve the in-app license acceptance and attribution wording? | Agents draft; owner approves |
| Q4 | Add a VAD dependency to the candidate runtime, or reuse a different cutter? | Same Silero VAD parameters as the current worker |
| Q5 | Add a display-only normalizer for spelled numbers, or show text as returned? | Show as returned in v1; revisit after seeing Review and task extraction on real output |
| Q6 | Maximum acceptable median and p95 segment-boundary offset versus turbo? | Owner picks; suggest median ≤ 0.5 s and p95 ≤ 2 s as a starting point to argue with |
| Q7 | Supply consented meeting recordings for G2 and G5, and run G10 on the installed build? | Needed; no recording is used otherwise |
| Q8 | Allow me to download the 141 MB ONNX weights for the first local qualification run? | Ask again at that point; the download is internet egress and is not done yet |

## 10. Acceptance criteria

1. With the lane absent, nothing changes: turbo remains the General default and all
   existing tests pass.
2. Readiness is false, with a Thai reason, when any of interpreter, dependencies, model
   files, manifest, hashes or license acceptance is missing. No network access occurs.
3. The model download fetches weights only, from the pinned host, revision and path,
   verifies SHA-256, writes transactionally, and can be cancelled and removed.
4. The worker emits valid `WhisperOutput`; `confidence` is `null`; `language` is `th`.
5. A tampered or truncated model file fails closed and never falls back to another model.
6. The job records model, revision, backend, device, `textStyle` and manifest hash.
7. The egress register lists the download, and the egress test fails on any other host.
8. The lane is selectable only after readiness passes and only for batch and import
   jobs; live transcription ignores it.
9. Gates G1 to G9 are recorded in a verification report. G10 is recorded separately
   with its environment. Until then the lane is labelled experimental in the UI.
10. License text, NOTICE and the attribution statement ship with the model files and are
    visible in Settings.

## 11. Risk and rollout

Risk: HIGH. Third-party weights under a revenue-gated license, a new interpreter and
dependency set, internet download, and a new transcript source.

Rollout, each step separately approved: (1) owner answers Q1 to Q8; (2) read the three
unread files and finalize this spec; (3) local qualification harness, no app change;
(4) runtime, worker and readiness behind a flag; (5) Settings flow and egress entry;
(6) installed check; (7) decide whether the label stays experimental.

## Version diff

| Version | Change |
| --- | --- |
| 0.1.1b → 0.1.2b | Added §7.1 pilot result on a fresh 55-clip LOTUSDIS holdout (OpenThai, Qwen, Whisper turbo) with caveats and downloaded-file hashes. Evidence only. |
| 0.1.0b → 0.1.1b | Q1 and Q2 answered by owner; NOTICE, `edge_onnx.py` and `transcribe.py` read (§3.1). Still draft; Q3 to Q8 open. |
| none → 0.1.0b | First candidate draft from the model card, README, LICENSE and file tree. No code and no download. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.2b | 2026-12-07 | candidate | Recorded the three-arm pilot result and file hashes in §7.1. | working-tree | Claude |
| 0.1.1b | 2026-12-06 | candidate | Recorded owner answers Q1/Q2; added §3.1 findings from NOTICE, `edge_onnx.py`, `transcribe.py`. | working-tree | Claude |
| 0.1.0b | 2026-12-06 | candidate | Drafted the opt-in OpenThai2.1 ASR Edge batch lane: runtime, timing, license, consent, qualification gates and eight owner questions. | working-tree | Claude |
