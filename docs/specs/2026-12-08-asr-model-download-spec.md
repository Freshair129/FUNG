---
version: "0.1.1"
created_at: "2026-12-08"
last_update: "2026-12-08"
status: "candidate"
superseded_by: null
attributes:
  domain: "desktop-runtime"
  doc_type: "specification"
  scope: "PROPOSAL ONLY — in-app, consented download of speech-recognition models (Whisper turbo, OpenThai Edge) so the installer does not carry them. No code until the owner answers §8."
  language: "English"
---

# FUNG Desktop — In-app download of speech-recognition models

## 1. Status

Proposal for owner review. It does not authorize implementation, and it does not authorize
any download by an agent. It is the speech-recognition sibling of the
[local summary model download spec](2026-12-07-local-summary-model-download-spec.md) and
reuses the manifest pattern of `diarization_addon.rs` (see
[egress register](../appendices/E-egress-register.md) §1.8).

## 2. Problem

The NSIS installer cannot carry the Whisper turbo model: `makensis` is a 32-bit program and
fails with `error mmapping datablock` when `.venv-whisper` is 2.1 GB (1.6 GB of it is
`models/large-v3-turbo/model.bin`). The same installer script compiles when that file is left out
(tested 2026-12-08, 250 MB result). The slim build exists
(`scripts/build_nsis_slim.ps1`) but a slim install cannot do batch import or any non-Thai
language, because nothing fetches the missing model and the app only reports
`FUNG Whisper model '…' is missing … Stage it with scripts/stage_whisper_runtime.ps1`, a
developer hint.

## 3. Goal

Settings › models shows each speech model with a state and a **Download** button. A slim
install works for what it ships (OpenThai Edge, Thai live) and tells a normal user, in plain
words, what to download for anything else. The full MSI keeps working with no download.

Non-goals: a model store, user-supplied arbitrary models, summary models (separate spec),
automatic or background downloads, telemetry.

## 4. Design

**Catalogue (compiled into the app).** One entry per model: id, display name, files, for each
file a pinned HTTPS URL, byte size and SHA-256, licence name and URL, install folder under
the app data directory (`models/<id>`), and which features need it.

| Id | Needed for | Source (proposed) | Licence |
|---|---|---|---|
| `large-v3-turbo` | batch import, non-Thai live, Whisper fallback | upstream Hugging Face repository (to be pinned; Q2) | to be read from the model card (Q4) |
| `openthai-edge` | Thai live meetings (default when present) | owner-supplied source; bundled today by `stage_openthai_edge.ps1` | OpenThai Community License 1.0 |

**Behaviour.**

1. States per model: `not installed`, `downloading`, `verifying`, `ready`, `failed`, `removing`.
2. A download starts only after a consent dialog listing file names, hosts, sizes and licences.
   The wording is owned by the owner (Q3); the app never auto-accepts. One action starts all
   files of one model.
3. Each file is verified against its pinned SHA-256 before use. A mismatch deletes the file and
   fails closed. Downloads resume, cancel, show progress, and check free disk space first.
4. Files live under the app data directory, never the install folder, so reinstall and upgrade
   keep them. Uninstall offers to delete them.
5. Model lookup order: app data `models/<id>`, then the bundled `.venv-whisper/models/<id>`.
   `require_bundled_whisper_model_for` gains this second location and a plain-language error
   that names the model and points to Settings.
6. Features that need a missing model show a card with the model name, size and a link to the
   Settings download; they never start a download by themselves.

## 5. Privacy and security invariants

1. No recording, transcript, account or device identifier is sent. The request carries the file
   URL and a `FUNG/<version>` user agent only (same as the diarization add-on).
2. Only the hosts in the catalogue are contacted; each is added to the egress register before
   release, and `tests/egressRegister.test.mjs` must pass.
3. HTTPS only; redirects only within the catalogue host list; no proxy credentials logged.
4. No Hugging Face token of the user is read or stored by this feature. A gated model is out of
   scope until the owner decides how tokens are handled (Q5).
5. Hashes are pinned; an update changes the catalogue in a release, not at runtime.

## 6. Verification the design requires

Unit tests with a local HTTP server: success, resume after cut, hash mismatch deletes the file,
disk-full refusal, cancel, wrong host redirect refused, catalogue/egress-register parity. A real
download of each pinned file is a manual gate that needs the owner's explicit permission for
the file names, sources and sizes.

## 7. Failure behaviour

Network loss pauses and keeps the partial file; a corrupt or truncated file is removed on
verification; a model missing at use time returns a typed error the UI turns into the card in
§4.6, never a crash or a silent switch to another engine.

## 8. Owner questions

| # | Question | Default if unanswered |
|---|---|---|
| Q1 | Ship the NSIS installer slim (no Whisper turbo) and rely on this download? | Yes, MSI stays full |
| Q2 | Source of `large-v3-turbo`: upstream Hugging Face (answered 2026-12-08 in chat: upstream; candidate) or a FUNG-hosted copy? | Upstream |
| Q3 | Who writes the consent and licence wording? | Answered 2026-12-08 in chat (candidate, not an approval): follow the recommended default. Default: Owner. |
| Q4 | Confirm the licence of the exact Whisper turbo files that will be pinned. | Answered 2026-12-08 in chat (candidate, not an approval): follow the recommended default. Default: Not shipped until read. |
| Q5 | Gated models and user tokens: allowed or out of scope? | Answered 2026-12-08 in chat (candidate, not an approval): follow the recommended default. Default: Out of scope. |
| Q6 | May an agent download each file once to compute hashes? (names, sources, sizes to be listed) | Answered 2026-12-08 in chat (candidate, not an approval): follow the recommended default. Default: No. |

## 9. Acceptance criteria

A slim install shows both models' states; Download of `large-v3-turbo` ends `ready` after hash
verification with no other software; batch import works afterwards offline; with the model
absent the user sees the card, not a developer message; egress register and its test updated;
uninstall offers to remove downloaded models.

## Version Diff

| Version | Change |
| --- | --- |
| 0.1.0 | First proposal. |
| 0.1.1 | Q1 to Q6 answered in chat (candidate). |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0 | 2026-12-08 | candidate | ASR model download design for owner review; no code authorized. | pending | Claude |
| 0.1.1 | 2026-12-08 | candidate | Owner chat answers to Q1-Q6 recorded; still not approved for implementation. | pending | Claude |
