---
version: "0.1.0b"
created_at: "2027-01-01"
last_update: "2027-01-01"
status: "candidate"
superseded_by: null
attributes:
  domain: "mobile-companion"
  doc_type: "specification"
  scope: "Phone as microphone, screen and keyboard for FUNG Desktop on the same LAN"
  language: "English"
---

# FUNG mobile companion: merged design

Status: candidate. Only Phase 0 (risk spikes) is approved: see the [direction decision](../decisions/2027-01-01-mobile-companion-direction.md). The product feature is not implemented. Spike evidence: [Phase 0 report](../verification/implementation-reports/2027-01-01-mobile-companion-phase0-spikes.md).
Merged from two independent agent designs.
Code references are to `origin/main` at `80122dd`. `rs/` means `src-tauri/src/`.

Labels: **[checked]** = source or page read during the merge. **[A]** / **[B]** = taken from one of the two source designs, not rechecked. **UNTESTED** = needs a run.

## 1. Summary

1. **No new server and no Docker.** Add live "talk" to FUNGWIRE, the opt-in encrypted LAN server already inside the desktop app.
2. **The phone is a thin surface**: microphone, screen, keyboard. Recognition, correction and translation run on the desktop in the room.
3. **Running text** comes from re-decoding the growing utterance while the button is held, then one final decode on release.
4. **Pair by QR with approval on the desktop.** No account and no internet needed. The six-digit account pairing stays.
5. **Translation is new** (FUNG has none). One button per speaker fixes language and direction.
6. **Android first**, in the existing Tauri app plus one Kotlin audio plugin.
7. **Order:** spikes, pairing, Thai dictation with editing, Thai-English translation, hardening.

"แบบที่ของ Code ทำ" is read as Claude Code voice dictation: text appears while speaking, dimmed until final; hold and tap modes. Its audio goes to Anthropic's servers and Thai is not among its languages [checked: https://code.claude.com/docs/en/voice-dictation]. FUNG copies the interaction only.

## 2. Starting point

| Exists | Evidence |
|---|---|
| LAN server, off by default, `0.0.0.0` on a random port, max 16 connections, Noise KK with fingerprint check | [checked] `rs/fungwire_server.rs:49,152,268-320`, `rs/fungwire.rs:167` |
| Only one real job type: send finished recording segments, get a transcript | [checked] `rs/fungwire.rs` (`Control`), `rs/fungwire_server.rs` |
| Android app with a Noise client, pairing screen, hold-to-talk orb | [A][B] `src/mobile/`, `rs/fungwire_client.rs` |
| Persistent ASR workers; plain `path` requests have no 4 s limit; language fixed at start | [checked] `scripts/transcribe_live.py:37,230-245`, `scripts/transcribe_openthai_live.py`, `rs/live_meeting.rs` (`LiveWorker::spawn`) |
| OpenThai Edge: Thai, CPU, about 0.06 s per 4 s piece on the reference PC, one piece up to about 30 s | [checked] `docs/decisions/2026-12-08-openthai-edge-default-thai-live-engine.md`, `scripts/openthai_edge.py:194` |
| Local LLM through Ollama, loopback only | [A][B] `rs/graph_build.rs:212-232` |

**Needed before live use:**

- Live audio in, partial text out, translation, and pairing without the cloud.
- A live PCM capture plugin; the current recorder writes AAC files [A][B].
- A revoke must also end open connections, and each turn rechecks it (H1).
- Connections that have not authenticated need a short timeout and their own limit (H2).
- The desktop keeps its listening port between enables (H3).
- The phone's identity key is wrapped by Android Keystore before public release (H4).
- The mobile Devices screen must allow LAN pairing without signing in (H5) [checked: `src/mobile/MobileApp.tsx:1042`].
- A repeatable Android build with a tracked project (roadmap MOB-01).

## 3. Docker

**Not needed.** The listener already exists in the app. A container would add Docker Desktop and WSL 2 to the install, limit GPU use on Windows to NVIDIA through WSL 2, raise a paid-licence question for large organisations, complicate LAN discovery, and still need an API back into FUNG for its data [A][B; https://docs.docker.com/desktop/features/gpu/]. Revisit only for a headless shared room server. Keep session logic free of Tauri types so that stays possible.

## 4. Architecture

```mermaid
flowchart LR
  subgraph Phone["Phone: FUNG Android"]
    MIC[Kotlin AudioRecord<br/>16 kHz PCM] --> RING[Rust ring buffer<br/>30 s, memory]
    RING --> CL[talk client]
    CL <--> UI[React: Talk, Live, Devices]
  end
  CL <-->|Noise over TCP, LAN| SV
  subgraph Desktop["Desktop: FUNG"]
    SV[fungwire server<br/>auth, grants] <--> TS[talk session]
    TS --> ASR[LiveWorker<br/>OpenThai CPU / Whisper GPU]
    TS --> FIX[glossary]
    TS --> TR[translate<br/>Ollama on loopback]
    TS --> ROOM[room view]
  end
```

New: `rs/talk_protocol.rs`, `rs/talk_session.rs` (takes ASR and translator as traits, testable without models), `rs/translate.rs`, `rs/pairing_local.rs`, `AudioStreamPlugin.kt`, `TalkScreen.tsx`, `contracts/fungwire-talk-v1.yaml`. Update the egress register.

## 5. Pairing and trust

```mermaid
sequenceDiagram
  participant D as Desktop
  participant P as Phone
  D->>D: "จับคู่มือถือ": 256-bit one-time secret, 2 minutes
  D-->>P: QR: version, desktop public key, ip:port list, secret
  P->>D: Noise IKpsk2 (phone key travels encrypted, secret proves it saw the QR)
  D->>P: handshake reply
  P->>D: name, platform, identity key
  D->>D: show the same 6 digits on both screens; user presses "อนุญาต"
  D->>P: accepted, grants
  Note over D,P: Later connections use the existing Noise KK
```

- `snow` 0.9.6 has `psk()` and applies PSK modifiers to IK [checked in the crate source]. The handshake with FUNG's keys is UNTESTED.
- Store nothing before the approval. The first IK message can be replayed, so it must have no effect.
- Scan inside the app (`tauri-plugin-barcode-scanner`); another app could claim a `fung://` link.
- **Local pairs are stored separately from cloud pairs** (`local:<fingerprint>`, `origin=lan`, no `cloudDeviceId`). The phone marks any peer with a `cloudDeviceId` as revoked when its cloud row is missing [checked: `MobileApp.tsx:828-853`, `mobileStore.ts:102-116`], so reusing the cloud record shape would revoke a LAN pair on a signed-in phone.
- Remove the login gate for LAN pairing (H5). A LAN pair grants no Supabase, backup or cloud-provider authority.

**Grants per phone, enforced on the desktop:** `talk` (on at pairing), `view_live` (asked once), `control_capture` (off). Existing paired phones keep only the transcription job until granted.

**Required hardening:** revoke closes live connections within 1 s and each turn rechecks (H1); 5 s pre-authentication timeout, a small separate pool and a per-address limit (H2); Android Keystore wrapping before public release (H4). A failed one-time code is only visible to the desktop as a missing or bad first encrypted message, so count attempts there.

## 6. Finding the desktop and transport

Order: cached `ip:port` (the desktop keeps its port, H3) → rescan QR or type the address → cloud address if signed in. mDNS `_fungwire._tcp` is added in the hardening phase, with no PC or user name in the advertisement. Discovery is only a hint; the handshake proves identity.

**Android 17 local network permission** [checked: https://developer.android.com/privacy-and-security/local-network-permission]: apps targeting SDK 37+ need `ACCESS_LOCAL_NETWORK` for any LAN TCP connection, including one to an IP from a QR code. A blocked connect looks like a timeout. The only mDNS route around it is the system service picker (`FLAG_SHOW_PICKER`). The app's target SDK is not in tracked source, so settle it in MOB-01 and design the permission screen now.

Guest or hotel Wi-Fi may isolate devices: offer the phone hotspot with the PC joined (UNTESTED). The first listen may raise a Windows Firewall prompt: show a self-test on the pairing panel and never change firewall rules silently.

Transport: TCP + Noise, a connection separate from file-transfer jobs, `TCP_NODELAY`. Audio up and text down at once needs a change to the single-owner `NoiseChannel`: try `snow`'s `StatelessTransportState` [checked: exists in 0.9.6] with explicit nonces; fall back to one connection per direction. Add `protocol_version` to `StatusReply` so the phone can say "อัปเดต FUNG บนเครื่องคอม".

| Direction | Message | Main fields |
|---|---|---|
| P→D | `TalkOpen` | mode, languages, client version |
| D→P | `TalkReady` | per language: live / final only / unavailable + reason; translator; grants |
| P→D | `TurnStart`, `TurnEnd`, `TurnCancel` | `turn_id` (phone UUID), side, source and target language, `last_seq` |
| P→D | audio frame | turn, `seq`, capture time, 100 ms PCM16 |
| D→P | `AudioAck` | highest contiguous `seq` |
| D→P | `Text` | `revision`, `stable`, `tentative`, state. Replaces, never patches |
| P→D | `Edit` | `expected_revision`, text, remember term |
| D→P | `Translation` | `source_revision`, text, done. Phone drops stale ones |
| D→P | `TurnError` / `Notice` | code, Thai message, retryable |

Limits: one active turn per phone, two phones, 60 s per turn (warn at 50), size caps on every frame.

## 7. Audio and running text

**Capture:** `AudioRecord`, `VOICE_RECOGNITION`, 16 kHz mono PCM16, Kotlin → Rust without passing the WebView (UNTESTED, first spike). Hold to talk; short tap latches; slide away cancels; presses under 300 ms are ignored; keep 300 ms after release. Foreground only in v1. After a dropped link keep up to 30 s of unacknowledged audio and resend from the last ack.

**Decode loop:**

```text
every tick (OpenThai 500 ms, Whisper GPU 1000 ms) if the worker is idle:
    write the current clause to a private temp WAV; decode it via a "path" request
    settled = common prefix of the last THREE results, minus the last 2 grapheme clusters
    tentative = the rest
clause longer than 12 s, or a 700 ms pause after 3 s: cut at the quietest point and freeze
on release: decode only the last clause; frozen clauses stay
delete temp WAVs
```

Never queue decodes; slow hardware updates less often instead. No Python worker change is needed for this. Settled text is solid and tentative text is dimmed and dotted-underlined, but **settled is not a promise**: in the Phase 0 replay the final decode still changed something in 18% of turns under this rule (about 3% of settled characters), against 50% with a two-result rule. The UI replaces text in place and briefly flashes what changed. Decoding only the last clause on release keeps the final fast; on 24 s turns it was no less accurate than one full decode.

**Engine per side:** Thai → OpenThai on CPU (live on any PC). Other languages → Whisper turbo on GPU (live); without a GPU, text appears after release. Language comes from the button, never from detection. Warm the workers when the Talk screen opens (cold start has taken 29 s [checked: `rs/live_meeting.rs` comment]); close them after 10 idle minutes. Keep the PC awake during a session.

**While a meeting is being recorded, talk is refused in v1.** Recording must not be put at risk; sharing the worker is later work.

## 8. Fixing wrong words

The raw recognised text is always kept. A user edit is final and no later machine result may overwrite it.

1. **Final decode** on release (automatic).
2. **Glossary** replacements, marked, one tap to undo. Thai needs an exact match of 4+ characters at a plausible boundary. For Whisper, also pass `hotwords` [A; faster-whisper 1.2.1].
3. **Tap to fix** (inline edit) and **"พูดใหม่"** (replace this bubble).
4. **"จำคำนี้"** after an edit, offered when the same fix happens twice. Nothing is learned silently.
5. **Local-model proofreading (later, optional, off by default):** returns a list of `{old, new}` edits only; reject if any edit does not match, more than 15% changes, or it touches a number, date, negation or currency; 2 s limit; off for the guest's side. Ships only if it damages at most 1% of 200 correct sentences.

## 9. Translation

One phone between two people, split screen, guest half rotated, one hold button per side. Each half shows its reader's language large and the other small, so the speaker can catch a recognition error. A side-by-side layout and a large-type desktop room view use the same bubbles.

- Translate frozen clauses and finals only, streamed. An edit re-translates that bubble.
- Flag digits that differ between source and translation (normalise Thai number words).
- Label "แปลโดยเครื่อง". The source stays visible.
- New streaming call with the same loopback, no-redirect, no-proxy guard as summaries. The prompt carries languages, glossary and two previous turns, with speech delimited as data and no tools. **No cloud fallback**, proven by a test.
- Whisper cannot do this: turbo is not trained to translate and Whisper only outputs English [A][B; openai/whisper README].

| Candidate model | Note |
|---|---|
| Typhoon Translate 1.5 4B | Thai↔English specialist; licence statements conflict |
| TranslateGemma 4B | Gemma terms; Thai coverage to confirm |
| The user's summary model | No extra setup; quality unknown |
| MADLAD-400 3B int8 (later) | Apache-2.0, CTranslate2, possible CPU lane |

NLLB is excluded (non-commercial). Pick by a blind Thai↔English test in Phase 0. The user installs the model (bring your own model); FUNG bundles none.

## 10. Offline, failures, privacy

After models are installed and devices paired by QR, talk and translation need the LAN and no internet service. Product wording: **"local by default"**.

| Situation | Behaviour |
|---|---|
| Desktop unreachable | Say so; offer to record and send later as the existing job. No fake live text |
| Link drops mid-turn | Keep recording up to 30 s, resume; beyond that, keep the text received and offer resend |
| Worker crashes | Restart once and replay from memory, else error with retry |
| Translator missing | Source text still works, with a setup hint |
| Microphone or LAN permission denied | Name the permission; do not report "desktop not found" |

Privacy defaults: audio in memory and a private temp WAV, deleted at the end of the turn and swept at startup; conversation text on screen only until "บันทึก" (saving arrives in the hardening phase); logs carry ids, counts and timings only; the existing cloud transcription executor is unreachable from talk code, with a test. Before a first conversation show the guest one line in their language: speech is processed on this computer and is not saved unless agreed. Legal wording needs the owner's review. The desktop shows a visible "phone is talking" indicator with a stop button.

"Send to PC" goes to a FUNG note or the clipboard. Typing into other Windows programs is not in v1: it gives a phone keyboard control of the PC and needs its own security review.

## 11. Mobile technology and screens

Keep Tauri 2 Android (min SDK 26, arm64). Add the barcode scanner plugin and a custom PCM plugin. If the audio spike fails, build a native Kotlin app before writing any UI. A browser page cannot be the microphone: browsers block it on plain-HTTP LAN pages [A; MDN getUserMedia]. iOS stays parked.

Tabs: **พูด** (dictate / translate), **สด** (follow the desktop meeting, read-only, pin a moment), **อุปกรณ์**. Existing Notes, Files and Graph move under "เพิ่มเติม". First use: scan → approve on PC → allow microphone → one Thai test sentence, in under 60 s. States to draw: not paired, searching, preparing model, ready, listening, finalising, reconnecting, desktop missing, permission blocked, recording in progress, language unavailable. Touch targets 48 dp or more; tap mode is the accessible alternative to holding.

## 12. Latency and hardware

Reference: owner's RTX 3060 12 GB PC and a Galaxy A07 [A, from project notes]. Same Wi-Fi, models warm. **Targets; all UNTESTED on real devices.** A desktop-only CPU replay (no phone, no network, machine busy) measured first Thai text at p50 0.56 s / p95 1.37 s and first settled text at about 2.2 s p50.

| Measure (p95) | Thai (CPU) | Other language (GPU) |
|---|---|---|
| First text after speech starts | 1.5 s | 2.5 s |
| Text lag while speaking | 1.0 s | 2.0 s |
| Release to final | 0.8 s | 2.0 s |
| Release to full translation, up to 15 words | 3 s | 4 s |

| Desktop | Thai live | Other live | Translation |
|---|---|---|---|
| No NVIDIA GPU | Yes (CPU-only laptop untested) | No, after release | Off until measured |
| 4 GB | Yes | Yes, not together with a 4B model | One model at a time, slow |
| 6 GB | Yes | Yes | Tight |
| 8 GB or more | Yes | Yes | Recommended |

Turbo needs about 2.1 GB for live use [checked: decision record]; the rest of this table is an estimate.

## 13. Phases

**Phase 0: prove the risks.** Repeatable Android build; Kotlin → Rust audio; duplex Noise; replay harness for the decode loop; translation blind test; network matrix.
- [ ] A clean checkout builds the debug app twice.
- [ ] The phone streams 10 minutes of audio with no missing frame.
- [ ] On 100+ Thai clips: latency, error rate and how often stable text changes are reported; final error rate within 1 point of a single full decode.
- [ ] 100 Thai→English and 100 English→Thai sentences (prices, dates, negation) rated blind; model chosen, licence settled.
- [ ] Home, office, guest Wi-Fi and hotspot results recorded.
- **Stop rule:** audio fails in Tauri → decide on native Kotlin before any UI.

Progress on 2027-01-01: the pairing handshake and duplex transport passed on loopback, and the decode loop was replayed on short clips. None of the boxes above is met yet; see the Phase 0 report.

**Phase 1: pairing and security.**
- [ ] Pairs with the internet unplugged and nobody signed in; also on a signed-in phone, and stays paired.
- [ ] Expired, reused, wrong or denied pairing leaves no record.
- [ ] Revoke cuts a live connection within 1 s. Sixteen idle sockets do not block a paired phone.
- [ ] Desktop restart keeps the port; cloud pairing and file jobs still pass.

**Phase 2: Thai dictation with editing.**
- [ ] 50 real turns meet the measured targets; misses are explained.
- [ ] 10 s Wi-Fi loss loses no audio; 40 s gives the stated message.
- [ ] Stale edits rejected; a user edit is never overwritten.
- [ ] No audio left on either device, including after a forced close.
- [ ] Packet capture shows no readable text or audio.
- [ ] Refused while a meeting records; 30-minute session without memory growth.

**Phase 3: Thai↔English translation.**
- [ ] Targets met on the reference PC; results recorded at each memory tier.
- [ ] A Thai and an English speaker complete five scripted tasks (price, time, directions, name, change of plan) unaided, 4 of 5 correct.
- [ ] No outdated translation shown as current; translator stopped still shows source text.
- [ ] Test proves no cloud call.

**Phase 4: hardening.** mDNS, glossary "remember", save conversation, Keystore, release signing, Android 17 permission test, Live tab and grants, optional proofreading and CPU translation lane.
- [ ] Three phones and two routers pass Phase 1 and 2 checks; battery and heat recorded; owner accepts the installed release build.

Parked: iOS, spoken translation, guest's own phone as a read-only view, several phones in one group, talk during a recording, relay across networks.

## 14. Risks

| Risk | Response |
|---|---|
| Android build not repeatable today | Phase 0 first |
| Live text for foreign speech needs a GPU | Say so before the user starts; final-only mode |
| Thai tentative text flickers | Measure; hold back the last characters; slow the tick |
| Phone-mic accuracy differs from the project's test corpus | Do not quote corpus figures; measure phone audio |
| Wrong translation in a serious conversation | Source visible, number warnings, machine label |
| Public Wi-Fi blocks the phone | Hotspot flow |
| Phone work disturbs a recording | Refused in v1 |
| Model licences (OpenThai revenue limit, Gemma terms, Typhoon conflict) | Keep notices; user installs translator; read licences first |
| Scope pulls effort from desktop | Phase 0 stop rule; each phase ships alone |

## 15. Owner decisions

See the [direction decision](../decisions/2027-01-01-mobile-companion-direction.md).

## 16. Not verified

No phone or real network was used. Kotlin→Rust streaming, Windows firewall and hotspot behaviour are untested. IKpsk2 with FUNG's key derivation and duplex Noise were tried only in a loopback spike. Translation quality for spoken Thai has no source and must be measured. Items labelled [A] or [B] were not rechecked while merging.
