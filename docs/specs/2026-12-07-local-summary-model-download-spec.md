---
version: "0.1.0b"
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
| 0.1.0b | 2026-12-07 | candidate | First draft: in-app download of a local summary runtime and model, gates and owner questions | working-tree | Claude |
