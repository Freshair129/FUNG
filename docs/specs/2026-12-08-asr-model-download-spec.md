---
version: "0.1.3"
created_at: "2026-12-08"
last_update: "2026-12-13"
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
5. Model lookup order (matches `src-tauri/src/lib.rs`, `prefer_installed_model` and
   `bundled_model_complete`): the bundled `.venv-whisper/models/<id>` wins when it is
   complete, meaning its key file exists (`model.bin` for `turbo` / `large-v3-turbo`,
   `encoder.onnx` for OpenThai Edge). A bundled folder that is missing or incomplete, for
   example from an interrupted staging, does not shadow a download: the model downloaded under
   app data `models/<id>` is used instead. This fallback applies to the `turbo` and OpenThai
   Edge profiles only; other profiles use the bundled path as before.
   `require_bundled_whisper_model_for` returns a plain-language Thai error that names the model
   and points to Settings › โมเดลถอดเสียง when neither location is complete.
6. Features that need a missing model show a card with the model name, size and a link to the
   Settings download; they never start a download by themselves.

## 5. Privacy and security invariants

1. No recording, transcript, account or device identifier is sent. The request carries the file
   URL and a `FUNG/<version>` user agent only (same as the diarization add-on).
2. Only the hosts in the catalogue are contacted; each is added to the egress register before
   release, and `tests/egressRegister.test.mjs` must pass.
3. HTTPS only; redirects only within the catalogue host list; no proxy credentials logged; extra trust (OS store, `FUNG_DOWNLOAD_CA_BUNDLE`) only adds roots, see §5.1.
4. No Hugging Face token of the user is read or stored by this feature. A gated model is out of
   scope until the owner decides how tokens are handled (Q5).
5. Hashes are pinned; an update changes the catalogue in a release, not at runtime.

### 5.1 Proxy and TLS behaviour of downloads

Read from `src-tauri/src/asr_model_download.rs` (`NetworkConfig`, `build_client_with`,
`fetch_file`), `src-tauri/Cargo.toml` and `src-tauri/Cargo.lock`. Covered by unit tests with a
local proxy and a local TLS server (no internet); not exercised on a real corporate proxy or a
real TLS-inspecting appliance. These settings apply to the model downloader's client only; the
LLM loopback client in `graph_build.rs` stays no-proxy and no-redirect.

1. Client: `reqwest::blocking::Client` (reqwest 0.12, locked at 0.12.28) with the user agent
   `FUNG/<version>`.
2. Proxy: by default reqwest's system proxy applies, read from `HTTP_PROXY`, `HTTPS_PROXY`,
   `ALL_PROXY` and `NO_PROXY` (either case), and on Windows from the system proxy setting
   (reqwest's documented behaviour; not verified here). Automatic configuration scripts (PAC /
   WPAD) are not supported. The optional environment variable `FUNG_DOWNLOAD_PROXY` (for
   example `http://proxy.corp:8080`) replaces the system proxy for model downloads only. An
   invalid value fails closed with the code `network_config`; the proxy URL, which may hold
   credentials, is never logged and never appears in an error.
3. TLS trust: `rustls-tls` with the bundled Mozilla roots (`webpki-roots`), plus every
   certificate in the operating system store (`rustls-native-certs`; the Windows certificate
   store on Windows), so a corporate CA installed by IT is trusted. The optional environment
   variable `FUNG_DOWNLOAD_CA_BUNDLE` points to a PEM file whose certificates are added as
   well. A missing, unreadable, malformed or empty file fails closed with `network_config`; it
   never falls back silently. Trust is only ever added to; certificate checks are not disabled
   anywhere, and the pinned SHA-256 of every file is still verified, so a proxy or CA cannot
   substitute content.
4. Timeouts: connect timeout 30 s (`connect_timeout`). No total deadline (`timeout(None)`),
   because the Whisper turbo file is about 1.6 GB. A stall limit of 60 s (`READ_STALL_TIMEOUT`)
   applies separately to the wait for response headers and to the gap between body chunks; on
   expiry the download fails with a network error and keeps the partial file for resume.
   Cancel is checked every 250 ms.
5. Redirects: followed up to 5 times and only to `https` URLs on a catalogue host
   (`ALLOWED_HOSTS`); a redirect to any other host is not followed and the download fails.
   A proxy does not change this check, because it is applied to the URLs, not to the proxy.
6. Logging: this module logs no proxy URL, credential or CA file path in errors. Credentials
   embedded in a proxy environment variable are handled by reqwest.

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
| 0.1.2 | §4.5 lookup order aligned with code (complete bundled model first, else downloaded); §5.1 proxy and TLS behaviour added. |
| 0.1.3 | §5.1: OS certificate store and optional extra CA bundle trusted; optional `FUNG_DOWNLOAD_PROXY`; downloader client only. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0 | 2026-12-08 | candidate | ASR model download design for owner review; no code authorized. | pending | Claude |
| 0.1.1 | 2026-12-08 | candidate | Owner chat answers to Q1-Q6 recorded; still not approved for implementation. | pending | Claude |
| 0.1.2 | 2026-12-11 | candidate | Lookup order corrected to match `lib.rs`; proxy/TLS/timeout behaviour documented from code. Status unchanged. | pending | Claude |
| 0.1.3 | 2026-12-13 | candidate | Proxy and custom-CA support for the downloader documented (§5.1); behaviour implemented with unit tests. Status unchanged. | pending | Claude |
