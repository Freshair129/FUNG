---
version: "0.1.0q"
created_at: "2026-12-07,Claude"
last_update: "2026-12-07,Claude"
status: "candidate"
superseded_by: null
attributes:
  domain: "local-first-audio-ai"
  doc_type: "specification"
  scope: "In-app download of a local summary model so summaries work without Ollama"
  language: "English"
---

# In-app local summary model (download on demand)

Draft proposal. It does not authorize implementation or any download. Owner questions are in §8.

**Direction note (2026-12-07, owner statement in chat, not a formal approval).** The owner
chose bring-your-own-model (BYOM, FUNG ships only the connector and no model) and a GPU-first
target of 4 to 8 GB of VRAM. See [the decision record](../decisions/2026-12-07-local-summary-bring-your-own-model-gpu-first.md).
Effect on this draft: the pinned-model download in §3 is optional, not the main path; Q1 (model
family), Q3 (hosting) and the model-licence part of Q-G1 and Q5 no longer decide the design;
Q2 and Q4 are answered in part (GPU first, 4 to 8 GB). §5.1 and §5.2 are evidence, not
decisions. Read the decision record before changing this spec so a decision is not redone or
invented.

## 1. Problem

Summary, recording Q&A and graph build call an Ollama server at `127.0.0.1:11434` with the
default model `llama3.1:8b` (`graph_build.rs` `call_llm`, `lib.rs` `DEFAULT_OLLAMA_*`). The
installer ships neither Ollama nor a model, and nothing checks for them first. A user who
installed only FUNG gets an error when pressing Summarize. Only graph build has a cloud
fallback (`cloud_executor::call_llm_with_fallback`); summary and Q&A do not.

Step D (PR #187) makes the failure explain itself. This spec is step A: let the user fetch
what is needed from inside the app.

## 2. Goal

In Settings the user sees "Local summary model: not installed" and a **Download** button. After
the download finishes, Summarize and Ask work with no other software, offline, with no meeting
text leaving the machine. The installer does not grow.

Non-goals: bundling a model in the installer; changing the transcription lanes; cloud
summary (see Q7).

## 3. Design

**Components the app downloads (never the installer):**

| Component | Purpose |
| --- | --- |
| Inference runtime | A pinned official `llama-server` build (llama.cpp) for Windows x64, CPU first |
| Model file | One pinned GGUF instruct model (see §5) |

**Behavior.**

1. Settings shows state: `not installed`, `downloading`, `verifying`, `ready`, `failed`, `removing`.
2. Download starts only after an explicit consent dialog that states file names, sources, sizes
   and licences (wording owned by the owner, Q5). One user action starts all files.
3. Each file has a pinned URL, size and SHA-256 compiled into the app. A file whose hash does
   not match is deleted and never used (fail closed). Download is resumable, cancellable and
   shows progress; disk space is checked first.
4. Files live in the app data directory, outside the install folder, so upgrades and uninstall
   behave as for other user data (uninstall must offer to delete them).
5. When used, the app starts `llama-server` on a random loopback port, with a per-launch token
   and no network egress, and stops it after an idle period or on exit. No other process may
   reach it.
6. Provider order for summary, Q&A and graph build: user-configured Ollama if reachable, else the
   FUNG-managed model if ready, else the existing failure with the step D guidance.
7. A new provider id (not `ollama-summary-intent`) records provenance in `model_runs`, with the
   model name, file hash and `runtime_location: local`.

**Adapter work.** `call_llm` speaks Ollama's `/api/chat` with `format: json`. `llama-server`
exposes an OpenAI-compatible `/v1/chat/completions`; JSON-only output needs a response format
or grammar. The call site needs an adapter chosen by provider kind, with the same timeout and
the same error text prefixes that `is_connection_error` and the job engine classify on.

## 4. Privacy and security invariants

1. No transcript text is sent anywhere. Only the model download touches the network, once, with
   consent.
2. The runtime binds to loopback only, uses a per-launch token, and is not reachable from LAN.
3. Files are pinned by SHA-256 and verified before first use and after any update.
4. No telemetry; logs contain no transcript text or file paths of recordings.
5. The downloader follows the existing egress register: add each host before release.
6. The runtime build is unsigned unless the owner signs releases; SmartScreen behavior must be
   checked on the installed build.

## 5. Model selection (not decided)

Candidates found by web search on 2026-12-07 and **not verified on their model cards**:
OpenThai 2.0 (27B, Apache 2.0 per its launch post, too large for ordinary laptops), an
OpenThaiGPT 1.5 7B GGUF (Qwen licence terms), Typhoon models (licence not checked), and
Qwen-family small models. No Thai summary quality, JSON validity, RAM or speed result exists
yet. Nothing is chosen until the gates in §6 pass.

### 5.1 First qualification probe (2026-12-07, not a gate pass)

Owner approved downloading two candidates. Both are Q4_K_M GGUF, 4B parameters, Apache-2.0 per
their model cards, run with llama.cpp b13041 `llama-server` (Windows CPU x64) on an i7-8700K
(12 threads) with 32 GB RAM, context 16,384. Inputs were synthetic Thai text written by the
agent, never real meetings. One run per case.

| Result | Typhoon2.5 Qwen3 4B | Qwen3-4B-Instruct-2507 |
| --- | --- | --- |
| File SHA-256 (matches model card) | `b3653029…` | `3605803b…` |
| 6-line meeting, JSON valid | yes (2 of 2 warm runs) | yes (2 of 2 warm runs) |
| 6-line meeting, time | 56 to 88 s | 90 to 153 s |
| 140-line meeting (5,662 prompt tokens), time | 1,366 s | 864 s |
| 140-line meeting, JSON valid | no (hit the 1,200-token output cap) | no (hit the 1,200-token output cap) |
| Peak RSS | about 6.4 GB | about 8.1 GB |
| Invented facts | `due` dates invented (year 2025 absent from source); on the 6-line case a 2023 date and an unrequested task | on the 6-line case none; on the 140-line case `due` dates invented (year 2025 absent from source) |

Reading: neither model passes Q-G2 or Q-G4 as configured. Single-pass summary of a long
transcript on a CPU-only laptop takes 15 to 23 minutes and 6 to 8 GB, and both models invent
due dates when the source has none. The 6-line case suggests Qwen3-4B-Instruct-2507 follows
"do not invent" better, but one sample proves nothing. The two speeds are not comparable (a
cold first run and background load were not controlled). Second probe, same day, Qwen3-4B-Instruct-2507 only: the 140-line transcript in five 28-line
chunks (700-token cap each) plus one merge call (1,500-token cap), with a prompt that forbids
years, requires `null` for absent dates and says an unconfirmed proposal is not a decision.
All six outputs were valid JSON and the final output contained no number absent from the
source (the invented dates are gone). Total time was 1,867 s (about 31 min), slower than the
single pass. The merge step then dropped every action and per-project detail and returned a
summary that only says nothing was confirmed, so the output is safe but not useful. The prompt
rules and chunking fix the invented facts; speed and detail retention are not solved.

Third probe, same day, same model and chunks, merge done in code (concatenate `points`, drop
exact duplicates, no second model call). Five of five chunks gave valid JSON, total 1,399 s
(about 23 min, five model calls). The merged output kept 68 points, no number absent from the
source, and no invented decisions or actions (all 70 source proposals were unconfirmed, so
zero is the correct count). Checked against the generator's own facts: 54 points matched
speaker, topic, day, month and amount exactly, none was wrong, and 14 used different wording
and were not checked by script. 70 proposals existed, so at most 68 were kept and at least 2
were lost or merged as duplicates. Code-side merge fixes the detail loss of the second probe,
but the model still needs about 23 minutes for a long transcript on this CPU, so Q-G4 is not
met. Caveats: synthetic, highly regular text; one run; the facts check only covers this
template, not free-form meetings.

Fourth probe, same day, same chunked transcript and code-side merge, new variables:

| Case | Total time | Valid chunks | Points kept | Invented numbers | Peak system RAM |
| --- | --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507, CPU (third probe) | 1,399 s | 5 of 5 | 68 | none | not measured in that run |
| Qwen3-1.7B Q4_K_M, CPU, thinking off | 253 s | 2 of 5 (3 hit the 700-token cap) | 21 of 70 | none | about 3.6 GB |
| Qwen3-4B-Instruct-2507, GPU (RTX 3060 12 GB, llama.cpp Vulkan build, all layers offloaded) | 73 s | 5 of 5 | 68 (68 of 68 matched the generator's facts, none wrong) | none | about 4.0 GB (excludes GPU memory) |

The 1.7B file is `Qwen3-1.7B-Q4_K_M.gguf` from `unsloth/Qwen3-1.7B-GGUF` (Apache-2.0 per its
card, 1,107,409,472 bytes, SHA-256 `b139949c…`). The Vulkan runtime is
`llama-b13041-bin-win-vulkan-x64.zip` (38,683,520 bytes, SHA-256 `ffacea74…`). GPU use was
inferred from the 8 s per chunk against about 300 s on CPU; the server log was not read for an
offload line.

Reading: on this CPU, shrinking the model to 1.7B cuts time to about 4 minutes but loses most
of the content, so it does not qualify. The 4B model on a GPU finishes the long transcript in
about 1 minute with no loss, which suggests the feature is workable on machines with a
discrete GPU and not on CPU-only machines (about 23 minutes). The runtime choice therefore
matters: a Vulkan build runs on any vendor's GPU, while the CUDA build is larger (about 235 MB
plus a 426 MB runtime pack) and NVIDIA-only. Caveats: one machine, synthetic regular text, one
run each, and the GPU timing includes a slower first chunk (41 s, model load).

Fifth probe, same day, Qwen3-4B-Instruct-2507 on the RTX 3060 (Vulkan, all layers offloaded),
Q4_K_M against Q8_0 to test whether quantization causes the invented dates. The Q8_0 file is
`Qwen3-4B-Instruct-2507-Q8_0.gguf` from `unsloth/Qwen3-4B-Instruct-2507-GGUF` (Apache-2.0 per
its card, 4,280,405,600 bytes, SHA-256 `391c1e41…`).

| Case | Q4_K_M | Q8_0 |
| --- | --- | --- |
| Single pass, old prompt: invented year in `due` | yes | yes (13 occurrences) |
| Single pass: JSON complete | yes | no (hit the 3,000-token cap) |
| Single pass: time | 47.8 s | 70.2 s |
| Single pass: peak GPU memory used, context 16,384, including about 1.4 GB already in use | 6.25 GB | 7.98 GB |
| Chunked, no-year prompt: invented numbers | none | none |
| Chunked: valid chunks | 5 of 5 | 4 of 5 (one hit the 700-token cap) |
| Chunked: points kept | 68 of 70 | 56 |
| Chunked: total time | 73 s | 68 s |

Reading: the invented years are not caused by Q4 quantization. They appear at Q8_0 as well and
disappear under the chunked prompt at both levels, so the cause is the prompt and the `due`
field shape (the model turns "21 มกราคม" into an ISO date and adds a year). Q8_0 gave no
measurable benefit here and costs about 1.7 GB more GPU memory at equal context. Q8_0's lower
point count came from one chunk reaching the output cap, so it is a limit setting and not
evidence about quantization. One run per case; chunked GPU memory was not measured; machines
with 4 GB VRAM were not tested. Working position, not a decision: Q4_K_M fits 6 to 8 GB cards
at a reduced context, and 4 GB cards need a smaller context or model that has not been tried.

Sixth probe, same day, simulation of a 4 GB card on the 12 GB RTX 3060: chunked transcript,
code-side merge, Q4_K_M, all layers on the GPU, context 4,096 (enough for 28-line chunks).
GPU memory is the increase over the idle reading taken before the server started (about
1.4 GB of other use).

| Model | GPU memory added | Total time | Valid chunks | Points kept | Invented numbers |
| --- | --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 | about 3.1 GB | 56 s | 5 of 5 | 68 of 70 | none |
| Qwen3-1.7B | about 1.6 GB | 36 s | 2 of 5 (3 hit the 700-token cap) | 21 of 70 | none |

Reading: the 4B model fits a 4 GB card with about 0.9 GB left for Windows and other programs,
so it works only on an otherwise idle card and was not tested for the spill into system memory
that would happen when it does not fit. The 1.7B model fits easily but, as on CPU, produces long
answers and loses content, which is model behaviour and not a hardware limit; a shorter-answer
prompt or a higher cap was not tried. This is a simulation: not a real 4 GB card, and no older
or slower GPU was timed. Synthetic text, one run each.

### 5.2 One consented real recording (2026-12-07)

The owner supplied an OBS recording of themself and a tester who consented (690.5 s of audio).
Everything ran locally; the transcript text stays in `F:\FUNG-data\llm-eval\real\` on the
test machine and is not in this repository.

| Step | Result |
| --- | --- |
| OpenThai Edge (ONNX, CPU) | 32 s including model load (about 21 times faster than real time); readable Thai, no punctuation, no speaker labels |
| Whisper large-v3-turbo, CPU (the app default) | stopped at 31% after about 15 min, no result |
| Whisper large-v3-turbo, GPU, first try | failed: `cublas64_12.dll is not found` (the bundled runtime ships CUDA-capable CTranslate2 without cuBLAS or cuDNN) |
| Whisper large-v3-turbo, GPU with cuBLAS and cuDNN wheels (1.8 GB) on PATH | 230 s |
| Summary of the OpenThai text, Qwen3-4B-Instruct-2507 Q4_K_M, GPU, context 4,096, 5 chunks | 37 s, 5 of 5 chunks valid JSON, about 3.1 GB GPU memory added, 52 points, 7 decisions, 7 actions, no year-like strings |

Observations: the summary matches the transcript, but the transcription errors carry into it,
"decisions" are too generous (several are opinions), and owners are generic words because the
text has no names. The summary was not checked against the audio by an agent; the owner is
asked to read it. Defaults: both the batch and the live Whisper workers default to CPU and
switch to GPU only through `FUNG_TRANSCRIPTION_PROFILE=gpu`; no settings screen for it was
found. Whisper and OpenThai Edge text were not compared for accuracy.

Tiered VRAM tests (12, 8, 6 and 4 GB budgets with larger open-weight Thai models such as
OpenJAI-v1.0-14B, ThaiLLM-8B-Instruct, OpenThaiGPT 1.5 7B and Typhoon2.1 Gemma3 4B) go in
§5.3, one tier at a time.

### 5.3 Tiered VRAM tests (RTX 3060 12 GB, Vulkan llama.cpp b13041, `-ngl 99`)

Rule: a model fits a tier when the GPU memory it adds (nvidia-smi before and after start) is at
most tier size minus 900 MiB (the desktop already holds about 1.1 to 1.5 GB). Context is 8,192
for the 12 GB tier and 4,096 below it. Each model ran the chunked summary on the synthetic
140-line transcript and on the consented real recording (counts only). One run each, one machine.

**Tier 12 GB (budget 11,388 MiB) — all 7 models fit**

| Model | GPU added (MiB) | Synthetic: valid chunks | Synthetic: points / fact check | Real: valid chunks, points, decisions, actions, time |
| --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 Q4 | 3,655 | 5/5 | 68, 68 exact, 0 wrong | 5/5, 51, 7, 7, 33 s |
| Typhoon2.1 Gemma3 4B | 3,199 | 0/5 (hit 700-token cap) | 0 | 5/5, 90, 8, 8, 53 s |
| Typhoon2.5 Qwen3 4B | 3,652 | 1/5 | 14, 14 exact | 4/5, 28, 1, 2, 30 s |
| Qwen3-1.7B Q4 | 2,099 | 2/5 | 21, 13 exact, 8 wrong | 4/5, 23, 21, 0, 26 s |
| OpenThaiGPT 1.5 7B | 4,837 | 4/5 | 6, none checkable | 4/5, 40, 15, 15, 61 s |
| ThaiLLM-8B-Instruct | 5,861 | 1/5 | 12, 12 exact | 4/5, 33, 1, 12, 70 s |
| OpenJAI-v1.0-14B | 9,631 | 5/5 | 6, none checkable | 5/5, 51, 6, 6, 53 s |

Notes: no model produced year-like strings on the real recording. Qwen3-4B-Instruct-2507 is the
most reliable on both inputs. The first run of the three largest models was contaminated (a
stale server on the same port) and was repeated; the first files are kept as
`tier12_run1_suspect`. ThaiLLM-8B returns its answer in `reasoning_content` unless
`enable_thinking` is false. Low "points" for a valid run (OpenJAI, OpenThaiGPT on synthetic
text) means the model answered tersely; quality was not judged by a person.

Next probes, if the owner wants them: an integrated or low-end GPU and a CPU-only laptop
(the realistic customer machine), real consented transcripts for Q-G2, and a CPU-friendlier
model between 1.7B and 4B.

**Tier 8 GB (budget 7,292 MiB, context 4,096) — 6 of 7 fit**

| Model | GPU added (MiB) | Fit | Synthetic: valid chunks, points / fact check | Real: valid chunks, points, decisions, actions, time |
| --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 Q4 | 3,108 | yes | 5/5, 68, 68 exact, 0 wrong | 5/5, 50, 7, 7, 32 s |
| Typhoon2.1 Gemma3 4B | 3,058 | yes | 0/5 | 5/5, 91, 9, 7, 42 s |
| Typhoon2.5 Qwen3 4B | 3,092 | yes | 2/5, 28, 28 exact | 4/5, 32, 1, 3, 31 s |
| Qwen3-1.7B Q4 | 1,584 | yes | 2/5, 21, 13 exact, 8 wrong | 4/5, 27, 22, 0, 19 s |
| OpenThaiGPT 1.5 7B | 4,804 | yes | 4/5, 6, none checkable | 5/5, 47, 13, 13, 43 s |
| ThaiLLM-8B-Instruct | 5,221 | yes | 1/5, 12, 12 exact | 3/5, 38, 0, 6, 68 s |
| OpenJAI-v1.0-14B | 8,982 | **no** (budget 7,292) | not scored | not scored |

The ranking is the same as at 12 GB: Qwen3-4B-Instruct-2507 is the only model that is valid on
every chunk of both inputs. Typhoon2.1 Gemma3 4B is valid on the real text but not on the
synthetic text (0 of 5 chunks).

**Tier 6 GB (budget 5,244 MiB, context 4,096) — 5 of 7 fit**

| Model | GPU added (MiB) | Fit | Synthetic: valid chunks, points / fact check | Real: valid chunks, points, decisions, actions, time |
| --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 Q4 | 3,019 | yes | 5/5, 68, 68 exact, 0 wrong | 5/5, 53, 7, 7, 34 s |
| Typhoon2.1 Gemma3 4B | 3,055 | yes | 0/5 | 5/5, 85, 12, 12, 45 s |
| Typhoon2.5 Qwen3 4B | 3,074 | yes | 2/5, 28, 28 exact | 5/5, 40, 1, 2, 30 s |
| Qwen3-1.7B Q4 | 1,584 | yes | 2/5, 21, 13 exact, 8 wrong | 3/5, 16, 13, 0, 20 s |
| OpenThaiGPT 1.5 7B | 4,626 | yes | 4/5, 6, none checkable | 4/5, 35, 19, 10, 48 s |
| ThaiLLM-8B-Instruct | 5,309 | **no** | not scored | not scored |
| OpenJAI-v1.0-14B | 9,042 | **no** | not scored | not scored |

**Tier 4 GB (budget 3,196 MiB, context 4,096) — 4 of 7 fit**

| Model | GPU added (MiB) | Fit | Synthetic: valid chunks, points / fact check | Real: valid chunks, points, decisions, actions, time |
| --- | --- | --- | --- | --- |
| Qwen3-4B-Instruct-2507 Q4 | 3,062 | yes (134 MiB spare) | 5/5, 68, 68 exact, 0 wrong | 5/5, 47, 7, 7, 33 s |
| Typhoon2.1 Gemma3 4B | 3,066 | yes (130 spare) | 0/5 | 5/5, 89, 13, 11, 46 s |
| Typhoon2.5 Qwen3 4B | 3,082 | yes (114 spare) | 2/5, 28, 28 exact | 4/5, 30, 0, 0, 29 s |
| Qwen3-1.7B Q4 | 1,665 | yes | 2/5, 21, 13 exact, 8 wrong | 4/5, 23, 19, 0, 18 s |
| OpenThaiGPT 1.5 7B, ThaiLLM-8B, OpenJAI 14B | 4,592 / 5,201 / 9,010 | **no** | not scored | not scored |

Caveats: the fit rule only measures GPU memory added by the model on a 12 GB card; it is not a
real 4, 6 or 8 GB card, and Whisper (about 2.1 GB, section 5.4) is not counted. The three 4B
models fit the 4 GB budget by only 114 to 134 MiB, so any other program using the GPU would
break it; Qwen3-1.7B is the only comfortable fit. At 4 GB, Whisper plus a 4B model does not fit.

**Frontier baseline (synthetic text only, no personal data)**

The same chunked prompt and code-side merge were run against Claude Sonnet 5.5 through the API
(an agent of the same model family wrote this test, so it is not independent). Results: with
the 700-token cap used for local models, 0 of 5 chunks were valid JSON (the answers were
longer); with a cap of 6,000, 5 of 5 were valid, 67 s in total, 51 points, 0 decisions (the
correct answer, because every proposal is unconfirmed), 66 actions, and no numbers that are not
in the source. The fact check could parse only 6 of 51 points (all exact, none wrong) because the
answer wording differs from the pattern, so accuracy against the planted facts is not yet
measured for the baseline. Gemini and GPT were not run (no usable key for them). The real
recording was not sent to any external service.

### 5.4 Live transcription worker (`scripts/transcribe_live.py`), 2026-12-08

Method: ten 4-second chunks of the consented real recording (from second 60) sent one by one to
the app's live worker, Whisper large-v3-turbo, Thai forced, on the RTX 3060. Counts and timings
only. One run each.

| Profile | Compute | Model load | Time per 4 s chunk (avg, min, max) | Real-time factor | GPU memory added |
| --- | --- | --- | --- | --- | --- |
| cpu (app default) | int8 | 9.3 s | 10.0 s (9.1 to 11.2) | 2.5 (too slow, falls behind) | none |
| gpu (`FUNG_TRANSCRIPTION_PROFILE=gpu`, cuBLAS and cuDNN on PATH) | float16 | 17.1 s | 1.26 s (0.37 to 8.1; the 8.1 s is the first chunk) | 0.32 (keeps up) | about 2.1 GB loaded, 2.3 GB peak |

Conclusion: on this machine the default CPU profile cannot keep up with live speech; the GPU
profile can, but only with the cuBLAS and cuDNN libraries that the bundled runtime lacks, and it
takes about 2.1 GB of VRAM that a summary model on a 4 to 8 GB card would also need. Not tested:
older or slower GPUs, a CPU-only laptop, overlapping windows, or a summary running at the same time.

**Live transcription quality (consistency only, no human reference).** The live worker (GPU,
Whisper large-v3-turbo, Thai forced) transcribed seconds 60 to 300 of the real recording in
4 s, 10 s and 30 s chunks. Each result was compared with the full-file Whisper turbo transcript of
the same range (1,711 reference characters). Character error rate (CER) is the edit distance
divided by the reference length, after removing spaces and punctuation.

| Chunk size | CER over the range | Median chunk CER | Chunks with text where the reference had none |
| --- | --- | --- | --- |
| 4 s (what the app sends) | 0.58 | 0.77 | 12 of 60 |
| 10 s | 0.52 | 0.60 | 0 of 24 |
| 30 s | 0.54 | 0.63 | 0 of 8 |
| Reference: full-file Whisper vs OpenThai Edge, whole clip | 0.59 | n/a | n/a |

Reading: the same model on the same audio disagrees with itself by about half the characters even
with 30 s chunks, and the two different engines disagree by the same amount, so this recording is
hard for the engines tried and the CER cannot tell which text is right (there is no human
transcript). The only difference attributable to chunk size is small: 4 s chunks are about 0.05 to
0.06 worse than longer chunks, and 12 of the 60 four-second chunks contain text where the
full-file transcript has none (possible invented text, or speech the full-file pass dropped; not
checked by ear). A time offset was ruled out (best alignment at zero shift). A short human
transcript of one or two minutes is needed before any claim about accuracy.

**Live transcription accuracy on a labeled set (pilot2).** The test machine already holds a
labeled sample from the LOTUSDIS Thai far-field meeting corpus (`F:\FUNG-data\pilot2`): 11
sentences, each recorded by 5 microphones (55 clips of 3 to 12 s, 3,610 reference characters,
human transcripts). The app's live worker (GPU, Whisper large-v3-turbo) was run on every clip, once
as a whole clip and once cut into 4 s pieces as the app does, and scored with the existing
`score.py` (word error rate over `newmm` words, character error rate) next to results already on
disk for other engines. One run each, 11 distinct sentences, so treat differences below about 5
points as noise.

| Engine | WER all | CER all | CER close mic (`con123`) | CER far-field Bluetooth mics (`bt3m`, `bt10m`) |
| --- | --- | --- | --- | --- |
| OpenThai Edge (ONNX) | 39.2 | 34.8 | 22.2 | 54.0 and 48.0 |
| Qwen ASR | 46.2 | 38.6 | 23.6 | 60.9 and 57.8 |
| Whisper turbo, live worker, whole clip | 64.1 | 51.5 | 27.7 | 81.2 and 81.7 |
| Whisper turbo, earlier batch run | 65.3 | 53.4 | 27.3 | 85.2 and 84.9 |
| Whisper turbo, live worker, 4 s pieces (app behaviour) | 68.7 | 55.1 | 33.2 | 84.2 and 85.1 |

Reading: on this labeled set the Whisper turbo model that the app uses for live transcription
makes clearly more errors than OpenThai Edge (about 16 CER points overall, 5 to 11 at the close
mic) and cutting into 4 s pieces costs a further 3 to 6 points. Far-field audio is poor for every
engine. This agrees with the real-recording check above (the Whisper full-file and OpenThai texts
differ by about half the characters), so the real recording is not an unusually bad case. The set
is small, read speech in a meeting-room setting, and not the owner's recordings. A larger sample
from the corpus part already on disk (`F:\FUNG-data\lotusdis`, 1.5 GB) would need no download. The
licence of that corpus was not checked here.

**Same test on a larger labeled sample (pilot3).** 60 further sentences from the same corpus part
already on disk (no new download), 5 microphones each: 300 clips, 1,276 s, disjoint from the
11 sentences above. Same engines and scoring; the Whisper batch run was not repeated (the live
worker uses the same model).

| Engine | WER all | CER all | CER close mic (`con123`) | CER `jbl` | CER `lav123` | CER far-field (`bt3m`, `bt10m`) | Blank outputs |
| --- | --- | --- | --- | --- | --- | --- | --- |
| OpenThai Edge (ONNX) | 40.1 | **31.6** | 15.5 | 20.7 | 17.3 | 54.6 and 49.8 | 0 |
| Qwen ASR | 46.1 | 36.5 | 20.3 | 24.0 | 21.8 | 59.6 and 57.0 | 0 |
| Whisper turbo, live worker, whole clip | 61.5 | 51.2 | 29.1 | 37.1 | 32.1 | 79.3 and 78.7 | 3 |
| Whisper turbo, live worker, 4 s pieces (app behaviour) | 63.5 | **52.8** | 29.8 | 40.1 | 33.1 | 81.4 and 79.7 | 3 |

The larger sample confirms the order: OpenThai Edge is best, Qwen ASR second, and the Whisper
turbo model that the app uses for live transcription is about 20 CER points behind OpenThai
overall (about 14 at the close mic). The 4 s cut costs 1 to 3 points here (3 to 6 on the small
sample), so the chunking is a minor factor. Far-field microphones are poor for every engine
and worst for Whisper. Same caveats: read meeting-room speech, not the owner's recordings, a single
run, and no check of the corpus licence. Qwen ASR needed its own Python environment
(`.venv-whisper-qwen-candidate`); the default evaluation environment has no torch.

**OpenThai Edge as the live engine (CPU, 4 s pieces).** The same pilot3 clips were cut into 4 s pieces
and run through OpenThai Edge (ONNX, CPU only, no GPU memory): WER 41.0, CER **32.4** (close mic `con123` 15.9,
`jbl` 21.4, `lav123` 17.9, `bt3m` 55.3, `bt10m` 51.3), 0 blank outputs. This is 0.8 CER points worse than the
whole-clip run (31.6), and about 20 points better than the Whisper turbo live worker (52.8). Paced at real-time
pace on the real recording (60 chunks of 4 s): p50 0.06 s, p95 0.08 s, max 0.09 s, no slowdown between the first
and second half, so it keeps up easily with the budget of 4 s and leaves the GPU free for a summary model. The
memory reading in that script returned 0 and is not valid; RAM use was not measured. One run, same caveats as above.

**OpenThai Edge on the owner's real recording (CPU, no reference).** Clip seconds 60 to 300 cut into 4 s, 10 s and
30 s pieces (60, 24 and 8 pieces). No piece was blank in any run; one 4 s piece was flagged for repeated text.
Output was 9.1 to 9.2 characters per second for every piece size (the full-file Whisper reference gives 7.1). CER
against the full-file Whisper transcript was 0.633, 0.642 and 0.636, so the piece size does not matter. Twelve 4 s
pieces had OpenThai text where the reference was empty; their audio level was normal (0.5 to 2.1 times the median)
and the live Whisper worker produced a similar amount of text there (21 to 51 characters against 23 to 56), so the
full-file reference skipped them. Compute time for 240 s of audio was about 3 s per piece size. This is a consistency
check only: there is no human transcript of this recording, so accuracy on the owner's real speech is still unknown.
Transcript text stays in the private folder and is not recorded here.

**Paced test (sets 1 and 2).** The same live worker was fed 4-second chunks at real-time pace on
the GPU profile. Set 1 ran Whisper alone; set 2 ran Whisper while a summary model summarized the
real recording at the same time (60 chunks, 4 minutes). Latency is the time from sending a chunk
to receiving its text; the budget is 4 s.

| Run | Chunks answered | Lost / errors | p50 | p95 | max | Verdict | GPU memory peak (whole card, MiB) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Set 1: Whisper alone | 158 of 158 | 0 / 0 | 0.69 s | 1.29 s | 6.14 s (first chunk) | keeps up; second half not slower than first | 3,667 |
| Set 2 + Qwen3-4B-Instruct-2507 | 60 of 60 | 0 / 0 | 0.71 s | 1.48 s | 1.68 s | keeps up | 6,670 |
| Set 2 + Qwen3-1.7B | 60 of 60 | 0 / 0 | 0.74 s | 1.56 s | 1.82 s | keeps up | 5,202 |
| Set 2 + OpenThaiGPT 1.5 7B | 60 of 60 | 0 / 0 | 0.76 s | **10.51 s** | 18.51 s | **falls behind** at the start (first half average 2.79 s, then recovers to 0.72 s) | 8,184 |

The summary runs finished normally while the live worker was active (Qwen3-4B-Instruct-2507:
5/5 valid chunks, 49 points, 36 s; Qwen3-1.7B: 3/5, 18 points; OpenThaiGPT 7B: 5/5, 45 points).
These are whole-card readings on a 12 GB card that includes about 1.3 GB for the desktop.
Reading: Whisper plus a 4B summary model peaks near 6.7 GB, so it does not fit a 4 GB or 6 GB
card and is tight on 8 GB; Whisper plus the 1.7B model peaks near 5.2 GB. A 7B model on the
same card made the live worker fall behind while it loaded. One run each; older GPUs were not
tested and the card here was never memory-starved, so no out-of-memory behaviour was observed.

**Frontier baseline on the real recording (text only).** With the owner's permission, the
transcript text of the real recording (not the audio) was sent to Claude Sonnet 5.5 through the
API with the same chunked prompt: 5/5 valid chunks, 42 points, 0 decisions, 2 actions, no
year-like strings, 30 s. The local models returned between 0 and 19 decisions (Qwen3-4B-Instruct-2507:
7), so they list more "decisions" than the frontier model does. Whether the frontier model is
right was not checked by a person. The content was not read by the agent. No audio was sent
anywhere; a speech baseline from Google or OpenAI was not run (no key available).

## 6. Qualification gates (before any in-app release)

| Gate | Condition |
| --- | --- |
| Q-G1 Licence | Commercial redistribution and download-on-demand allowed; notices shipped |
| Q-G2 Thai summary quality | Owner-supplied or synthetic consented transcripts; agent review plus owner read of a sample; no fabricated facts |
| Q-G3 JSON validity | The `story`/`refs`/lists schema parses on at least the agreed rate over the fixed set |
| Q-G4 Resources | Peak RAM and time for a 30-minute and 60-minute transcript on a CPU-only laptop, reported |
| Q-G5 Size | Download size and disk footprint within the cap the owner sets (Q2) |
| Q-G6 Installed check | Download, summarize, ask, remove, uninstall, on an installed build in an isolated profile |

## 7. Failure behavior

Offline during download: resumable, clear message. Hash mismatch: delete, show failure, never run.
Disk full: stop before starting. Server fails to start or run out of memory: Summarize shows a
specific message and falls through to Ollama if configured; it never silently sends text to the
cloud.

## 8. Owner questions

| # | Question |
| --- | --- |
| Q1 | Which model family may we qualify first (Thai quality versus size versus licence)? |
| Q2 | Maximum download size and minimum RAM you will accept for this feature |
| Q3 | Where do the files come from: the upstream host directly, or a mirror under your control (FUNG-Releases)? A mirror needs the licence to allow it |
| Q4 | CPU only first, or also a GPU build? |
| Q5 | Consent and licence wording shown before download (owner approves; an agent will not write the final text) |
| Q6 | Should the download button also appear in the first-run flow, or only in Settings and on the failed-summary message? |
| Q7 | Should summaries also be allowed to use the cloud fallback when the user has set a key (opt-in, as graph build does today)? |
| Q8 | Permission to download candidate models for qualification, one named file at a time |

## 9. Acceptance criteria

1. With no Ollama installed, an installed build can download, verify and use the model for
   Summarize and Ask, offline afterwards.
2. A tampered file is refused and removed.
3. No transcript text appears in any network request; verified with the app's egress register
   and a packet capture on the installed build.
4. Remove and uninstall delete the files with the user's consent.
5. Gates Q-G1 to Q-G6 recorded with evidence.

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0b | 2026-12-07 | candidate | First draft: in-app download of a local summary runtime and model, gates and owner questions | a2ce7ed | Claude |
| 0.1.0c | 2026-12-07 | candidate | Added §5.1 first probe of two 4B models (speed, RAM, JSON validity, invented dates) | e1b54f2 | Claude |
| 0.1.0d | 2026-12-07 | candidate | Added chunked and code-merge probes (no invented numbers, detail kept, still about 23 min) | 0801e76 | Claude |
| 0.1.0e | 2026-12-07 | candidate | Added 1.7B CPU and 4B GPU (Vulkan) probes: 1.7B loses content, 4B on GPU takes about 73 s | 9afdddd | Claude |
| 0.1.0f | 2026-12-07 | candidate | Added Q4 vs Q8 probe: invented years are a prompt effect, not quantization; GPU memory figures | 2be6f7b | Claude |
| 0.1.0g | 2026-12-07 | candidate | Added simulated 4 GB card probe: 4B adds about 3.1 GB, 1.7B about 1.6 GB | 39c00bd | Claude |
| 0.1.0h | 2026-12-07 | candidate | Added direction note (BYOM, GPU-first), §5.2 real-recording results and the Whisper GPU library finding; linked the decision record | working-tree | Claude |
| 0.1.0i | 2026-12-07 | candidate | Added §5.3 tier 12 GB results for 7 models (counts only) | working-tree | Claude |
| 0.1.0j | 2026-12-08 | candidate | Added §5.3 tier 8 GB results and §5.4 live transcription worker timings (CPU vs GPU) | working-tree | Claude |
| 0.1.0k | 2026-12-08 | candidate | Added §5.3 tier 6 and 4 GB results and a frontier baseline on synthetic text | working-tree | Claude |
| 0.1.0l | 2026-12-08 | candidate | Added paced live-transcription results (sets 1 and 2) and the frontier baseline on the real recording | working-tree | Claude |
| 0.1.0m | 2026-12-08 | candidate | Added live transcription consistency test (CER by chunk size, no human reference) | working-tree | Claude |
| 0.1.0n | 2026-12-08 | candidate | Added live-worker accuracy on the labeled pilot2 set against OpenThai Edge and Qwen ASR | working-tree | Claude |
| 0.1.0o | 2026-12-08 | candidate | Added pilot3 results: 60-sentence labeled sample, live worker vs OpenThai Edge and Qwen ASR | working-tree | Claude |
| 0.1.0p | 2026-12-08 | candidate | Added OpenThai Edge live-engine test: 4 s pieces accuracy and paced CPU latency | working-tree | Claude |
| 0.1.0q | 2026-12-08 | candidate | Added OpenThai Edge consistency test on the owner's real recording (counts only) | working-tree | Claude |
