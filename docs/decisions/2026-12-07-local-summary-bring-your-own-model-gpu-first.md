---
version: "0.1.0b"
created_at: "2026-12-07,Claude"
last_update: "2026-12-07,Claude"
status: "candidate"
superseded_by: null
attributes:
  domain: "local-first-audio-ai"
  doc_type: "decision-record"
  scope: "How FUNG obtains and runs the local summary model: bring-your-own-model, GPU-first"
---

# Decision Record — Local summary model: bring your own model, GPU-first

## Document control

| Field | Value |
|---|---|
| Decision owner | Product owner (direction stated in chat on 2026-12-07; no signed approval) |
| Status | `candidate` |
| Date | 2026-12-07 |
| Related requirements | none yet |
| Related specifications | [Local summary model spec](../specs/2026-12-07-local-summary-model-download-spec.md) (sections 5.1 and 5.2 hold the evidence) |
| Superseded by | none |

This record keeps the owner's stated direction so later work does not redo it or guess it.
It is not formal approval. It does not authorize shipping any model or runtime, and it does
not approve the in-app consent wording (the owner writes that).

## Context

Summary, recording Q&A and graph build call a local Ollama server that the installer does
not ship. The first spec draft (v0.1.0b) proposed that the app download one pinned runtime and
one pinned model after consent, which made model licence, hosting and a single chosen model
central questions (Q1, Q2, Q3, Q5).

In the session of 2026-12-07 the owner stated:

1. Most ordinary computers already have a discrete GPU; target cards with 4 to 8 GB of VRAM
   (for example GTX 1060 Ti, RTX 3050, RTX 5060). Design for the GPU, not the CPU.
2. Model licences are not a concern for FUNG because the product uses bring-your-own-model
   (BYOM): the user finds and supplies the model, FUNG ships only the connector, and no model
   is distributed by FUNG.
3. Test open-weight Thai models in tiers by VRAM (12, 8, 6 and 4 GB), taking the current test
   machine (RTX 3060 12 GB) as the baseline, and test on real consented recordings.

## Decision

1. **BYOM.** FUNG does not bundle, host or pin a model. The user chooses a model file or an
   existing server and FUNG connects to it. FUNG may list tested models as suggestions.
2. **Connector, not a model.** The app talks to a local OpenAI-compatible endpoint (a
   `llama-server` process or the user's Ollama). Provider order and the adapter work in spec
   section 3 still apply; the pinned-model download in spec section 3 becomes optional.
3. **GPU-first.** Qualification targets are GPUs with 4 to 8 GB of VRAM. CPU-only machines are
   a documented fallback with a stated limit, not the design target.
4. **Summarize in chunks and merge in code.** One pass over a long transcript invents
   absent facts (for example years in `due`); chunking with a prompt that forbids years and
   asks for `null` fixed it at Q4 and Q8, so quantization is not the cause (spec section 5.1).
5. **Local only.** No transcript text leaves the machine for summary; the runtime listens on
   loopback only (spec section 4 is unchanged).

## Alternatives considered

| Option | Benefits | Costs/risks | Reason not selected |
|---|---|---|---|
| Pinned runtime and one pinned model downloaded in app (spec v0.1.0b design) | Predictable quality; one tested file | FUNG becomes the model distributor: licence review, hosting, hash pinning, consent text per model | Owner chose BYOM; kept as an optional convenience only |
| Bundle a model in the installer | Works offline at install | Installer grows by gigabytes; same distribution duties | Rejected earlier by the owner ("do not put it in the installer") |
| Cloud summary fallback | No local hardware needed | Sends meeting text out; against local-first | Not selected; still an opt-in question (spec Q7) |
| CPU-first design | Works on every machine | About 23 minutes for a long transcript with a 4B model on an i7-8700K (spec 5.1) | Owner target is GPU hardware |

## Consequences

### Positive

- No model licence or hosting work for FUNG; the user owns that choice.
- Large GPU speedup measured: a 4B model took 73 s on GPU against 1,399 s on CPU for the same
  chunked synthetic transcript (spec 5.1).

### Negative / trade-offs

- Quality is no longer under FUNG's control; a user may pick a model that invents facts. The
  app needs guard rails (prompt rules, chunking, post-checks) and a "tested models" list.
- GPU support needs runtime libraries. The bundled Whisper runtime ships CTranslate2 with CUDA
  support but not cuBLAS or cuDNN, and defaults to CPU (spec 5.2). A Vulkan `llama-server`
  runs on any vendor's GPU and needs no extra libraries.
- Machines without a usable GPU stay slow; this is accepted and must be said in the UI.

### Required follow-up

- Update spec Q1, Q3 and Q5 to match this direction (the spec carries a direction note).
- Finish the tiered VRAM tests (12, 8, 6, 4 GB) and record them in the spec.
- Check the licence notice duties for the runtime FUNG itself distributes or downloads
  (llama.cpp), which is a separate question from model licences.
- Decide how the app picks GPU for transcription and for live transcription (today the
  default is CPU and only an environment variable switches it).
- Owner approval of this record and of the consent wording before implementation.

## Security, privacy, and AI impact

Transcripts stay local; only a user-initiated model download touches the network. A
user-supplied model file is untrusted input: load only formats the runtime accepts, never
execute code from it, and show the file name and size before use. Rollback: remove the
connector setting and fall back to the existing Ollama path with the step D guidance.

## Verification and review

Evidence is the probes in the spec (synthetic text, one run each, one machine) and one
consented real recording of about 11.5 minutes. None of it is a gate pass. Review by the owner
is still required.

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
|---|---|---|---|---|---|
| 0.1.0b | 2026-12-07 | candidate | Recorded the owner's BYOM and GPU-first direction with evidence and follow-up | working-tree | Claude |
