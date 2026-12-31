---
version: "0.1.0"
created_at: "2027-01-01"
last_update: "2027-01-01"
status: "beta"
superseded_by: null
attributes:
  domain: "mobile-companion"
  doc_type: "verification"
  scope: "Phase 0 spikes that needed no installation, download or phone"
  language: "English"
---

# Mobile companion Phase 0 spikes — 2027-01-01

Base revision `80122dd`. Windows 11, 12 logical CPUs, RTX 3060 12 GB. The machine was busy with another GPU program for the whole session, so **timings are pessimistic and noisy**. The GPU was not used by these spikes. Scripts were throwaway and are kept outside the repository; this report cannot be rerun from the repository alone.

## Not done, and why

| Item | Blocker |
|---|---|
| Repeatable Android build | No Android NDK and no Rust Android target installed; downloads need the owner's permission |
| Phone → Rust audio stream | Depends on the build, plus a phone |
| Translation blind test | No dedicated translation model installed; GPU busy. Harness and 100 sentences are ready |
| Network matrix, firewall prompt | Needs a phone, the networks and the owner |

## 1. Pairing handshake and duplex transport (loopback)

`snow` 0.9, X25519 keys derived from ed25519 seeds as in `device_identity.rs`, built with `cargo --offline` from cached crates.

| Check | Result |
|---|---|
| `Noise_IKpsk2` with the correct one-time secret, then identity key bound to the handshake key | Pass |
| Wrong one-time secret | Fails: the phone rejects message 2. The desktop only sees that no valid first encrypted message arrives |
| Wrong desktop key | Fails: desktop rejects message 1 |
| Replayed message 1 | **Accepted again**, as Noise IK allows. Nothing may be stored or shown before a valid first encrypted message |
| `Noise_KK` with stateless transport, 6,000 frames each way (3,200 bytes up, 256 down), two threads per side | Pass, all in order, 0.18 s |
| Same, paced at 100 ms, 100 frames each way | Pass |

Scope: loopback TCP, no Wi-Fi, no loss, no reconnect, no nonce persistence, not integrated with FUNG.

## 2. Running text by re-decoding (Thai, OpenThai Edge, CPU)

300 labelled clips of 3–6 s from the local evaluation set used for the OpenThai decision (its licence has not been checked), replayed as a held button: re-decode the growing audio every 500 ms, one decode in flight, 4 encoder threads. Decode time was added to the simulated clock; no capture or network delay is included.

| Measure | Result |
|---|---|
| First text after speech start, p50 / p95 | 0.56 / 1.37 s |
| Decode time for 4 s of audio, p50 / p95 | 0.16 / 1.04 s |
| Character error rate, final decode | 31.6% (matches the 32.4% on record for this set) |
| Character error rate, last partial before release | 35.6% |

**Settled-text rules** ("turns changed" = the final decode or a later partial altered anything already shown as settled; "characters replaced" = share of settled characters the final replaced):

| Rule | Turns changed | Characters replaced | First settled text p50 |
|---|---|---|---|
| Two results agree | 50.2% | 5.6% | 1.55 s |
| Two agree, hold back 2 clusters | 40.2% | 5.4% | 1.70 s |
| Three agree | 24.0% | 4.1% | 2.05 s |
| Three agree, hold back 2 | 17.6% | 3.3% | 2.16 s |
| Three agree, hold back 8 | 10.4% | 2.1% | 3.06 s |

The original two-result rule does not give stable text. The design now uses three agree with 2 held back, and states that settled text can still change. Turns shorter than the settling delay show only tentative text.

**By microphone** (final error rate): close or near microphones 15.5–20.7%; far-field 49.8–54.6%. A phone held near the speaker should be nearer the first group, which is **not measured**.

**Long turns** (40 turns of about 25 s made by joining clips): clause freezing at 12 s scored 34.5% error against 35.6% for one full decode. A full decode took p95 4.4 s here, so release should decode only the last clause.

## 3. Translation harness

100 sentences (50 per direction: prices, times, negation, directions, names, changes, spoken fillers, numbers), written by the agent and not reviewed by a native speaker. The harness talks only to local Ollama, never downloads, and writes a blinded rating sheet. It was smoke-tested on 4 sentences with a 0.5B model on CPU. **No translation quality or speed result exists.**
