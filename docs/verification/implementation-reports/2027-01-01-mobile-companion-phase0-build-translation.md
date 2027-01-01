---
version: "0.1.0"
created_at: "2027-01-01"
last_update: "2027-01-01"
status: "beta"
superseded_by: null
attributes:
  domain: "mobile-companion"
  doc_type: "verification"
  scope: "Phase 0: Android build feasibility and first translation measurements"
  language: "English"
---

# Mobile companion Phase 0 — Android build and translation — 2027-01-01

Follows [the first Phase 0 report](2027-01-01-mobile-companion-phase0-spikes.md). Base revision `ce5a26b`. Windows 11, RTX 3060 12 GB, GPU idle at the start. The owner approved downloading the Android NDK, the Rust Android target, Gradle files and two translation models.

## 1. Android debug build

**Result: an arm64 debug APK builds (`dev.fung.local` 0.1.6, 409 MB, of which 402 MB is the unstripped Rust library) and passes `apksigner verify`.** It was **not installed or started on a phone or an emulator**.

Installed or downloaded for this: NDK r29 (`29.0.14206865`, 834 MB archive, SHA-1 checked), Rust target `aarch64-linux-android`, and Gradle 8.14.3 and 9.1.0 with their dependencies.

| Step | Finding |
|---|---|
| Rust core for `aarch64-linux-android` | Compiles (about 7 minutes) |
| First build | **Failed**: `resource path ..\.venv-whisper doesn't exist`. `tauri.android.conf.json` had `"resources": {}`, which a JSON merge patch treats as "change nothing", so the Android build inherited the desktop resource list. Fixed with `"resources": null`. On a machine that has `.venv-whisper`, the old setting would presumably have packed it into the APK (not tested) |
| Symbolic link of the native library | Not permitted on this machine. The existing fallback in `scripts/mobile_android.ps1` handles it |
| Gradle on Java 25 (the only JDK present) | Gradle 8.14.3 fails with `Unsupported class file major version 69` |
| Android platform | The generated project asks for platform 36 and build tools 35.0.0; only platform 37.0 and build tools 36.0.0 are installed |

To get the APK without further installs, the **generated** project was altered locally: Gradle 9.1.0, the unused `rustBuild` task stubbed out, and an init script forcing platform 37.0 and build tools 36.0.0. None of this is committed. **The repository's build script therefore still does not produce an APK unaided on this machine.** It expects JDK 17 under `.toolchains/jdk17`; installing JDK 17 and platform 36 would likely remove the workarounds (not tested). No `.env` was used, so this APK has no cloud configuration.

### Rebuild with JDK 17 and platform 36 (same day)

The owner then approved JDK 17 and Android platform 36. Eclipse Temurin `17.0.21.1+2` and `platform-36_r02` from Google were unpacked inside the worktree's `.toolchains` (checksums matched; no system environment variable or default Java changed), and the Android project was regenerated from scratch.

| Run | Result |
|---|---|
| Regenerated project, `scripts/mobile_android.ps1 build-debug` | **Failed**: `Failed to find Build Tools revision 35.0.0`. The symbolic-link fallback ran first, as before |
| Same, calling Gradle with one override: build tools 36.0.0 | **Succeeded** (409 MB, `apksigner verify` passes) |

So the Gradle 9.1.0 change, the stubbed `rustBuild` task and the platform 37.0 override are no longer needed. **The repository's build script still does not produce an APK unaided on this machine**: Android Build Tools 35.0.0 is missing. Installing it would likely close that gap (not tested). As before, automatic SDK downloads were switched off in the generated `gradle.properties` so that the build could not install anything by itself.

## 2. Translation

Models: `scb10x/typhoon-translate1.5-4b` (2.5 GB), `translategemma:4b` (3.3 GB), and `qwen3.5:9b` (6.6 GB, already installed, as a general-purpose comparison). 100 sentences, 50 per direction, written by the agent. Each translation model got its published prompt format. Temperature 0, through local Ollama.

### Speed (median per sentence)

| Model | GPU: first token / total | CPU only: first token / total (60 sentences) |
|---|---|---|
| Typhoon Translate 1.5 4B | 0.06 / 0.27 s | 0.49 / 1.54 s |
| TranslateGemma 4B | 0.10 / 0.24 s | 1.91 / 3.63 s |
| qwen3.5 9B | 0.12 / 0.29 s | not measured |

Typhoon had one unexplained 20 s request on the GPU. Speed was not measured while speech recognition was running at the same time.

### Quality — provisional

Rated **by the agent, not by the owner or a native-speaker panel**, with model names hidden. Treat the counts as a screen for obvious failures, not as an accuracy score.

| Model | English→Thai: meaning wrong / awkward (of 50) | Thai→English: meaning wrong / awkward (of 50) |
|---|---|---|
| Typhoon Translate 1.5 4B | 1 / 1 | 5 / 4 |
| qwen3.5 9B | 1 / 4 | 5 / 0 |
| TranslateGemma 4B | 6 / 1 | 4 / 1 |

Failures worth designing around:

- **Thai clock times**: "ห้าทุ่มสิบห้า" (23:15) became 5:15 p.m. (Typhoon) or 10:15 PM (qwen3.5). "half past two" became 02:30 (Typhoon).
- **Names**: Thai personal names were altered by Typhoon and TranslateGemma.
- **Safety-relevant text**: TranslateGemma rendered a peanut allergy as a bean allergy and garbled a dosage; Typhoon turned "are you allergic to peanuts?" into a question about losing a bean game.
- qwen3.5 once mixed Chinese characters into Thai.

No model is clearly good enough to show a translation without the source text beside it.

## Licences

Typhoon Translate 1.5 4B's pages state different terms (Apache 2.0, the Gemma licence, and OpenTyphoon's terms). TranslateGemma is built on Gemma 3 and is subject to Google's Gemma terms. Neither was reviewed legally. Both were used for local testing only.

## Still not done

Install and run on a phone, phone-to-desktop audio, network and firewall tests, translation with speech recognition running, and a rating by the owner (a blinded sheet is kept outside the repository).
