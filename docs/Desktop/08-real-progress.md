---
version: "0.3.57b"
created_at: "2026-07-05T13:15:00+07:00,ATHER"
last_update: "2026-12-03"

status: "beta"
superseded_by: null
attributes:
  domain: "local-first-audio-ai"
  doc_type: "real-progress"
  scope: "FUNG"
---

# 08 - Real Progress

## Merged since 2026-11-01 — status as of 2026-12-03

Source of record: `git log --merges origin/main` at `85c7c0e` and the merged PR
list. Everything below is merged to `main` and verified at source/test level only
(Rust, frontend and script tests, CI). No installed-app, hardware or owner
acceptance is recorded for it: the newest report in
[implementation-reports](../verification/implementation-reports/) is dated
2026-11-07, and no passing E5 endpoint report exists. The two installed audio
gates (PID and endpoint) stay open; nothing is tagged or released after v0.1.1.
Statements about installed runs below come from PR descriptions, not from
verification reports. Dates are GitHub UTC merge times.

| Area | Merged | State |
| --- | --- | --- |
| Routed capture fixes from E5 installed reruns | PR #108, #109, #111, #114, #116 (2026-11-08/09); #123, #124, #132, #133, #136 (2026-11-25/26) | Fixes for #106, #107, #110, #113, #115, #125, #126, #135 and fresh source ids; #112 diagnostics only. Source/test. The fixed build has not been re-run through E5. #136 pins GenesisBlock `41e026b`; a >11 min installed recording was not run. #134 and #112 remain open |
| Diarization in-app add-on (#137) | PR #138 spec, #141 (2026-11-26/27) | Install, token, gated-model fetch, remove from Settings. PR #141 reports an installed NSIS UAT on a separate identity (install, cancel, links, bad token, remove); it is not a verification report. Real token, model download and diarizing a real recording not verified. Licence audit: [report](../verification/2026-11-26-diarization-runtime-licence-audit.md) |
| Meeting tasks P1–P4 | PR #143 spec, #144, #145, #146, #147 (2026-11-28/29) | P1 local confirm/assign, P2 CSV and Minute of Note `.md`, P3 Zuri, P4 Trello and Notion; Jira deferred. Dispatch off by default (`FUNG_TASK_DISPATCH*` flags). Tested with fake transports; no real Zuri/Trello/Notion, no Excel or installed check. Spec [v0.5.0](../specs/2026-11-27-meeting-task-assignment-and-dispatch.md) |
| Voice identity P0–P3b | PR #149, #150, #151, #158 (2026-12-02) | P0 spec/contract, P1 roster and confirmed-name resolver (not tried in the running app), P2 offline qualification harness, P3b embedding worker not called by the app. Model qualification NOT_RUN; ECAPA worker path not run. Plans: [P1](../plans/2026-12-01-voice-identity-p1-roster-and-resolver.md), [P2](../plans/2026-12-01-voice-identity-p2-qualification-harness.md) |
| Fixes #127, #128, #131, #129 and runbook #130 | PR #153, #154, #155, #159 (2026-12-02/03); #157 docs | Summary schema-echo failure, stale banner after long transcription, queued-job wait reason, routed plan restore and close-time wait notice; E5 runbook 0.1.1b. Source/test. PR #159 lists a manual installed test as needed before release |
| Brand and UI | PR #139, #140 (2026-11-27) | App icons, breathing glow, home hero art. Checked in a dev browser only |
| CI | PR #142 (2026-11-28) | Dependabot `/scripts` Python 3.11 pin; unconfirmed by a Dependabot run |

In review, not done: PR #156 (voice identity P3a), #148 (meeting-task dispatch
contract alignment), #152 (dependency bump). Open issues: #134, #112, #94, #79,
#81, #82. The 2026-11-01 sections below remain the latest PID and installed
audio evidence. The plan [endpoint-first release plan](../plans/2026-11-07-endpoint-first-release-plan.md)
checklists were not re-ticked here. The version numbers 0.3.54b to 0.3.56b have
no changelog rows in this file.

## PID Resume packet localization — 2026-11-01

The [upstream report](../verification/implementation-reports/2026-11-01-pid-upstream-boundary.md)
now distinguishes observed near-zero restart PCM from unverified coverage in QPC
gaps. All twelve historical first-active packets contain 64 near-zero frames
then marker frames 480–895; this does not identify the responsible component.
Native no-capture configuration queries return only 480 buffer frames for requested
0/1/5 seconds. The first raw-receiver attempt is refused while HDMI is NotPresent;
after user confirmation, four actual PCM16/Float32 runs complete in A/B/B/A order.
All four fail: +441-frame Resume deficits, four QPC gaps each, and Stop deficits.
Independent raw Float32 has the same near-zero prefix without AUTO/SRC flags or
FUNG's Rust/writer path. Independent audit is replayed exactly; this still does
not identify an OS-internal cause or establish a product repair. Both installed
mode gates remain open; no new application package/merge/tag.

## PID upstream boundary — 2026-11-01

The [packet-boundary investigation](../verification/implementation-reports/2026-11-01-pid-upstream-boundary.md)
searches original received stereo within each rendering epoch, with documented
correlation/timestamp limitations. A new isolated renderer records successful
submission boundaries and supports 0/10/50 ms Stop-to-destruction comparisons.
After both HDMI devices return, six native runs in forward/reverse order find
that retaining the stopped source client roughly 50 ms brings Stop-edge deltas
within 48 frames, while all Restart edges remain approximately 441 frames and
timeline gaps persist. All six whole runs fail. A no-provider ETW session probe
returns access denied. No product fix, new application package acceptance, merge
or release is established.

## PID root attribution — 2026-11-01

The [owned root/child comparison](../verification/implementation-reports/2026-11-01-pid-root-attribution.md)
finds that both selecting the renderer directly and selecting its silent supervisor
still lose transition samples. Both native readers exit 101 while independent
endpoint references exit 0 without reported faults. This does not support a
parent-PID substitution or establish an OS-internal cause. No production fix or
new installed acceptance follows; merge/tag remain gated on both full modes.

## Routed export/recovery and remaining capture gates — 2026-11-01

The [source-aware consumer report](../verification/implementation-reports/2026-11-01-endpoint-export-recovery.md)
records installed two-source WAV export, repeat artifact reuse, paused playback
commands and exact source-to-export PCM correspondence. Candidate 3 also recovers
a six-second committed prefix after deliberate process termination; two reopen
runs preserve all six WAV hashes and return the same verified result. This is
bounded committed-prefix recovery, not power-loss or uncommitted-tail recovery.
Legacy filename-based consumers still reject routed sources.

Candidate 3's separate 180-second-marker endpoint run completes 74,974 ms with
both sources passing two Stop/Resume cycles and the unchanged PCM/leakage gates.
Export from that same recording matches every source PCM sample. The earlier
candidate 2 overflow and candidate 3 repeated-marker NOT_PROVEN results remain
preserved. These are bounded installed backend checks, not full UI qualification.
Full installed acceptance remains open: PID Stop/Resume still fails the unchanged
48-frame edge bound (Stop −1,504/−1,984; Resume +441/+441 frames). Earlier dated entries
below are historical checkpoints, not the current implementation inventory.
No merge/tag/release is authorized by these partial results.

## Routed playback owner boundaries — 2026-10-29

The [candidate playback/quarantine contract](../specs/2026-10-29-routed-playback-quarantine-contract.md)
and [verification checkpoint](../verification/implementation-reports/2026-10-29-routed-playback-owner-boundaries.md)
record a private reader with 12 fixture tests passing and a quarantine lease
with 17 targeted tests passing. A private queue prototype has three passing tests;
independent review found remaining queue contention and memory-accounting
risks. Follow-up changes still require verification and review. The
isolated SDK lock test is not installed acceptance. Source-aware playback is
not exposed in the product. Subsequent PID call-trace runs recorded four and
three discontinuities with clean reference probes; both installed gates remain open.

## PID Stop versus destruction — 2026-10-29

The [owned native comparison](../verification/implementation-reports/2026-10-29-pid-stop-hold-diagnostic.md)
finds immediately destroying the renderer loses measured edges, whereas holding
the stopped actual client during the pause yields near-zero edge deltas in both
cycles. The held subject still reports three timeline gaps and exits101; both
whole-run verdicts FAIL. This identifies a meaningful fixture lifetime boundary,
not a supported way to retain arbitrary third-party clients. Product repair,
full installed PID/endpoint acceptance, merge and tag remain open.

## HDMI engine-period admission — 2026-10-29

The [actual read-only query](../verification/implementation-reports/2026-10-29-hdmi-engine-period-admission.md)
succeeds on both explicit HDMI endpoints with fresh Active/nondefault/idle/muted
guards. Default/fundamental/min/max and current period are all480frames at48kHz
(10ms) in their current stereo Float32 format with API-default client properties.
No smaller period is advertised; the conditional audio study is NOT_RUN. No
product source, stream initialization or host setting changes. Baselinefff68af
hosted CI succeeds; this does not close original PID or full endpoint acceptance.
No new repair installer, merge/tag/release.

## Direct acquisition rejected; legacy recovery admission fixed — 2026-10-29

The [backend/guard checkpoint](../verification/implementation-reports/2026-10-29-capture-backend-and-recovery-guard.md)
finds no verified independent direct-PID replacement in the inspected primary
sources. A matched, cfg(test)-only direct GetBuffer experiment still loses
1,504 frames before Stop and441 after Resume in both cycles; baseline itself
also produces1,504, so this is not a demonstrated improvement. Original/mono/
writer byte custody and fault-free controls are independently checked. No new
PID method is enabled in production or presented as a repair package.
Legacy recovery is separately corrected to reject routed ownership before paths/
adoption/finish/gap-fill; RED5 and recovery GREEN15 preserve SDK frontier, seven
tables and media. This source guard is not implemented source-aware recovery or
an installed five-state acceptance. Both full installed gates remain open;
the user has only this host. No merge/tag/release.

## PID original-buffer boundary — 2026-10-28/29

The [original stereo diagnostic](../verification/implementation-reports/2026-10-28-pid-original-buffer-diagnostic.md)
retains bytes before decode/ReleaseBuffer. Both raw channels still lack 1,984
active frames before Stop and 441 after Resume in both cycles. Independent
scalar downmix reproduces all decoded mono, and all 12 writer chunks retain
those bytes. Loss is present in delivered GetBuffer content; Windows internals
and unretrieved packets remain unproved. No production PID repair is established.
The test-only seam has two meaningful RED tests, 40 focused passes, 890 full
library passes (13 native ignored), fmt/strict Clippy and a non-test release build
with diagnostic markers absent. That build is not installed or launched. Both
full installed gates remain open; no merge/tag/release.

## Installed audio retest — 2026-10-28

The [fresh retest](../verification/implementation-reports/2026-10-28-installed-audio-retest.md)
runs after both HDMI devices return. Native pre-clock mono matches all writer
PCM bytes, but missing active PID bands already exist at that boundary. Actual
installed PID still loses 1,984 frames before Stop and 441 after Resume in both
cycles. Two installed dual-endpoint runs pass PCM/separation components; full
source-aware playback/export/custody/recovery acceptance remains open. Actual
routed recording metadata shows active then inactive; the stopping transient is
not observed. Playback rejects unsupported routed sources. Three explicit export
jobs fail; automatic PID postprocessing outputs do not override capture failure.
Orderly reopen preserves project/recording metadata; a later full extended-path
seal preserves 32 files. No merge/tag/release; both complete installed gates are
not passed. Earlier failures and hardware-blocked n01 remain historical evidence.

## Installed audio remediation — 2026-10-27

The [remediation checkpoint](../verification/implementation-reports/2026-10-27-installed-audio-remediation.md)
corrects routed recordings appearing inactive while their native owner is
recording/draining, and adds fresh Genesis source admission to desktop playback
before any media path/PCM inspection. Real legacy preparation still works;
unsupported routed consumers remain fenced. A test-only bounded decoded-native
mono tap is ready before PID clock/queue/writer processing; it is diagnostic
evidence infrastructure, not a repair of the original transition loss.

Independent source review has no blocking findings. Rust 1.99.1 full library
**885 passed / 13 ignored**, integration **17 passed**, formatting and strict
Clippy pass. The new native attempt stopped before any child/capture/render
because both selected HDMI endpoints became **NotPresent**. Latest actual audio
remains PID FAIL and endpoint NOT_PROVEN; package/native/installed acceptance
must be read separately. The new isolated NSIS candidate installs with its actual
hash verified; two hidden API boot/close cycles preserve a fresh project and exit
0. This is non-audio installed smoke, not active-source/UI acceptance.
No merge/tag/release.

## Installed PID / endpoint audio UAT — 2026-10-27

The [installed audio campaign](../verification/implementation-reports/2026-10-27-installed-pid-endpoint-audio-uat.md)
installed the actual `f06c9f1` UAT candidate in its isolated profile after the user
announced readiness. PID still loses **1,984 frames before Stop and 441 after
Resume in both cycles** against a fault-free independent control; its capture
job fails with four lost intervals. Dedicated endpoints finalize two separate
source streams, but one cycle has an unbounded 457-frame fading tail; aggregate
endpoint acceptance remains **NOT_PROVEN**. Independent offline reanalysis
reproduces the results; source tests do not override these installed observations.

Actual subtitle-export probes reject missing transcripts. Orderly close/reopen
preserves the project, four recording metadata rows and all 13 selected WAV
chunk hashes; both app runs exit 0. This does not prove crash recovery, source-aware
consumers or UI acceptance. The two apparatus-invalid endpoint attempts and
monitor timeout remain documented. **Original #96 stays open; no merge/tag/release.**

## PID packet lifecycle candidate — 2026-10-27

The [offline PID lifecycle checkpoint](../verification/implementation-reports/2026-10-27-pid-packet-lifecycle-candidate.md)
corrects independently reproduced packet-progress/cancellation defects: Stop
starvation inside continuous draining, empty acquisition hot retry, abandoned
readiness/late activation, wait-failure masking and cleanup-error ownership.
The native adapter uses the same private driver exercised by scripted tests;
backend, decoder, clock, format, flags, wait duration and PCM/gap criteria remain.

Characterization passes once; six intended RED regressions fail against the
extracted baseline before correction. Frozen corrected source passes **31 focused
tests (2 native probes ignored)**, **873 full library tests (12 ignored)**,
**17 integration tests**, **12 custody-contract checks**, Rust 1.99.1 formatting
and strict all-target Clippy. Independent source review has no blocking findings.
Suite counts overlap. Actual device audio has not been tested by this work.

A new isolated NSIS candidate (2,116,581,508 bytes) was built with Rust 1.99.1 and
app ID `dev.fung.uat.pidguard20261027`; its installer/executable hashes are frozen
and independently checked. Package evidence is separate from source tests.
The user explicitly deferred audio tests; this stage does not install or launch
the candidate. **Original #96 transition loss remains unqualified.** Both PID and
dedicated-endpoint installed audio must pass before merge/tag/release.

## Runtime guard and installed negative checks — 2026-10-27

The [runtime guard checkpoint](../verification/implementation-reports/2026-10-27-runtime-guard-package-qualification.md)
adds a production native-owned endpoint group, authoritative Storage binding
reads, revocable runtime observers and Tauri start/status/stop. Source-scoped
failure/drain handling, old-cleanup guard ownership and lazy project-directory
creation are corrected and independently reviewed. Legacy PID mode remains;
explicit microphone-disabled input is additive and defaults preserve existing UI.
Pending/final routed media is fenced from unsupported legacy consumers.

The broad local snapshot has **855 Rust library passes, 12 ignored**. A subsequent
Rust 1.99.1 CI lint correction passes 30 targeted tests, exact-toolchain strict
Clippy/formatting and actual frontend/NSIS build. Hosted `b8c1f65` then passed
frontend/Clippy but failed two library fixtures using the runner's short Temp
ancestor: **853 passed, 2 failed, 12 ignored**. The integration suite did not run.
The owned-fixture correction now passes
**857 library tests, 12 ignored**, **17 integration tests** on Rust 1.99.1 and
**32 routed tests under a real 8.3 Temp alias** (including `aliased=true`).
Exact-head hosted verification remains a separate gate. Production alias/reparse
policy remains strict; the fixture-only update leaves runtime package inputs
unchanged. The rebuilt isolated package C
preserves its actual project through upgrade and orderly
reopen; **23 negative/metadata IPC calls pass** without desktop input control,
real capture, WAV output or forced termination. Both installed processes exit 0.
Original package failures and the corrected test-apparatus failures remain in
the linked report; earlier checkpoints below are historical and compositional.

This does not qualify two-source native PCM, actual endpoint/PID audio capture,
source-aware UI/MCP/recovery/export or release. User deferred audio tests while
source/package work continued. **Keep PID mode; no merge/tag/release until both
installed capture modes pass.**

## Earlier native-client attribution checkpoint — 2026-10-27

The [n03 report](../verification/implementation-reports/2026-10-27-native-client-session-attribution.md)
identifies the exact rejected capture-client session while preserving strict
rejection and failed-state custody. Passive audit plus portable CI fixtures pass
783 library tests (12 ignored), strict Clippy, packet/adapter and scoped checks.
Hosted successor CI remains separate. A [native lifecycle subplan](../plans/2026-10-27-native-capture-session-lifecycle-plan.md)
records the next unimplemented authority/race/negative-test work; both installed
capture modes and release remain open.

## Routed native seam and failed n01 checkpoint — 2026-10-26

The working-tree successor adds a private exact-frame/future-barrier packet seam,
recoverable source-writer rejection and a test-only owned native probe. The
[n01 diagnostic report](../verification/implementation-reports/2026-10-26-routed-native-seam-n01-diagnostic.md)
records primary UnknownSession quarantine and a later no-visible-PCM consequence;
the rejected runtime owner is not identified. A secondary 10,000-row SDK query
failure was corrected with retained RED and 6 passing probe checks (1 ignored).
The integrated successor library suite passed 777 tests (12 ignored). A subsequent
diagnostic-only probe update passed 9 checks (1 native ignored) and strict Clippy;
the earlier argument-count warning is corrected. Native n02 still failed before
ready, now identifying the rejected process as the probe's own exact process
generation. Actual client-bound proof and any narrow runtime policy remain open.
Earlier totals below remain historical. No clean two-source native/installed pass or new Live/MCP
capture execution is claimed. Both endpoint and original PID #96 release gates
remain open.

## Exact-frame writer checkpoint — 2026-10-26

The [bounded source writer](../verification/implementation-reports/2026-10-26-source-writer-foundation.md)
adds independent source queues, exact-frame chunks/tails, durable custody appends
and explicit private failure/orphan handling. Eleven integrated writer tests and
the full 733-test library suite pass (11 ignored), as do strict all-target Clippy,
formatting and independent review. This is a trusted Rust API with no active
capture/IPC caller. Native startup/barrier and the
[consumer enforcement map](../verification/implementation-reports/2026-10-26-routed-consumer-guard-audit.md)
remain integration work. PID #96 still fails; no new installed acceptance/release.

## Source custody checkpoint — 2026-10-26

The [source-custody foundation](../verification/implementation-reports/2026-10-26-source-custody-foundation.md)
adds schema v16 and trusted in-process Rust registration, atomic append/checkpoints,
quarantine/closure and ledger access validation. Thirteen integrated custody tests
and v15-to-v16 install/reinstall/reopen pass. The full library suite passes 722
tests (11 ignored), strict all-target Clippy and formatting pass, and independent
review accepts the foundation scope.
This does not activate source-aware capture, guard existing consumers, or add
UI/MCP execution. The actually executed owned MF44.1 diagnostic still FAILS
transition preservation. No new installer, installed acceptance, merge or tag.

## Source routing checkpoint — 2026-10-25

Branch source `607079f` adds read-only native inventory/admission and async Tauri
inspection commands; 708 Rust library tests, the 16-policy subset, separate native
inventory smoke and Clippy pass. [Foundation scope](../verification/implementation-reports/2026-10-25-route-admission-foundation.md)
does not include a multi-source capture executor, UI/MCP capture control or a new
installed package. Owned two-endpoint [native feasibility](../verification/implementation-reports/2026-10-25-dedicated-endpoint-feasibility.md)
passes bounded source separation/Stop-recreate checks.

The [PID follow-up](../verification/implementation-reports/2026-10-25-pid-producer-lifecycle.md)
still fails. User explicitly retains PID mode and blocks release until both PID
and endpoint modes pass. Existing installed evidence below remains compositional
history; no new installer, merge, tag or release is claimed at this checkpoint.

## Installed 0.1.2 workflow and native follow-up — 2026-10-24

The installed `9b2ed86` package records 21.35 seconds of populated system audio,
produces eight transcript rows and summary output, supports playback and a saved
transcript edit, and retains five recordings/17 transcript rows/46 unchanged
chunk hashes after normal close/reopen. Archive correctly retains partial-track
warnings and clears the detail warning when a clean recording is selected.
Earlier packages separately proved spoken microphone output, data-preserving
reinstall and durable-chunk crash recovery. Quality remains deferred.

Source review, 683 Rust tests, Clippy, composed frontend checks, hosted frontend/
Rust CI and an actual single-import developer MCP workflow pass at `9b2ed86`.
The bounded native application writer preserves continuous and stalled-writer
audio, but selected-process Stop/Resume still loses active samples (issue #96).
Installed UAT also found microphone-only WAV export that omitted populated system
audio (issue #97). The correction passes independent review, 692 Rust tests,
Clippy, the 12-check native custody matrix and composed package checks. Rebuilt
installed `40be411` now exports both channels with exact source PCM for system
and application recordings; retries retain audio IDs/paths/hashes. Reinstall and
normal reopen preserve six recordings, 21 transcript rows and 52 checksum-valid
chunks, including the edited subtitles. Hosted frontend/Rust CI and the actual
single-import developer MCP workflow pass at this source head. Issue #96 remains
the release blocker; no new renderer-transition acceptance is claimed.
No merge, tag or publication is claimed. See the
[installed acceptance report](../verification/implementation-reports/2026-10-23-installed-releasefix-uat.md).

## CPU capture reliability and microphone follow-up — 2026-10-23

CPU recording now defers model decoding until Stop to prevent inference from
blocking the bounded capture queues. Post-meeting jobs require transcript and
optional-runtime readiness; fresh alternate app IDs isolate their media defaults.
Headless ONIKUMA recording with input raised to 85% produced usable signal and
three local CPU transcript segments. Rust 654 tests, 34 focused frontend tests,
build and Clippy pass. Rebuilt installed-package acceptance remains open. See
the [remediation evidence](../verification/implementation-reports/2026-10-23-capture-backpressure-remediation.md).

## Desktop meeting workflow UI and capture source candidate — 2026-10-22

The approved Home → Live → Archive flow now has explicit microphone-only,
system-audio, and active-application source choices; Windows application audio
uses process-loopback capture and retains source provenance in the existing
system channel. Recording-scoped PCM measurements feed separate microphone and
remote-source waveform lanes. Settings categories use a horizontal tab grid.
Saved mockup PNGs, hashes, the design amendment, and implementation/design-QA
reports are indexed in the docs tree.

The full TypeScript unused-symbol check, production build, focused Desktop and
audio/design suites, design-token check, full Cargo check, Rust format, and 26
targeted Rust tests pass. The affected Desktop runtime surfaces contain no seeded sample meeting,
person, task, or decorative waveform data. The unreachable legacy P1–P4
dashboard was removed. These are source/build and browser-preview results: the
preview reports `NATIVE_UNAVAILABLE`, and installed microphone, system-loopback,
application-loopback, saved-recording, and reopen/review UAT remain NOT RUN for
this change. Overall workflow acceptance stays **OPEN** until native UAT passes.
See the [implementation report](../verification/implementation-reports/2026-10-22-desktop-meeting-workflow-mvp.md),
[design QA](../verification/implementation-reports/2026-10-22-desktop-ui-design-qa.md),
and [mockup evidence](../design/mockups/2026-10-22-desktop-mvp/README.md).

## Product MCP bridge candidate — 2026-10-20

MCP-00 inventory and MCP-01 contract v0.1.4b are accepted. The MCP-02 source
candidate adds a default-off IPv4 loopback Streamable HTTP bridge, discovery,
health/capability/permission reads, job list/get/control, and durable
idempotent retry/cancel recovery through the existing Genesis/job paths. The
candidate's Rust/frontend/workflow checks passed before implementation review.
Review findings for notification dispatch and unbounded job-list reads have
been patched in the current working tree; post-fix Rust library tests, frontend
build, and workflow MCP acceptance pass. Independent re-review remains open.
MCP-02 remains REVIEW. See the
[implementation report](../verification/implementation-reports/2026-10-20-product-mcp-implementation.md).

This is source/test evidence only. Independent implementation review,
packaged app and third-party MCP client interoperability are pending; MCP-03+
remain not started until MCP-02 is accepted. No microphone capture, provider
egress, external write, or release claim follows from this candidate.

## Latest microphone capture and stop-timer finding — 2026-10-20

The user completed a microphone-only capture in isolated app id
`dev.fung.uat.autonotice20261020` using the ONIKUMA M530; system loopback
remained off. The database marks recording
`b9b4d9ff-c5cf-4a3e-a390-bce80b0e9d19` completed at **21,930 ms**. Three
contiguous PCM chunks were present, each contained nonzero signal, their
SHA-256 values matched the database ledger, and SQLite `integrity_check`
returned `ok`. The requested short sample was longer than five seconds; the
measured duration is the saved duration, not a five-second capture.

The UI continued showing elapsed-time growth (`0:26` → `0:44` → `1:00`) while
the recording was still finalizing. A source correction now freezes the first
elapsed value on entering the stopping state; `node --test
tests/callmdLiveWorkspace.test.mjs` passed **16/16** and `npm run build`
passed. A native UAT-ID package using app id
`dev.fung.uat.timerfix20261020` is built and hash-verified. The user approved
installation and launch, but the candidate had not been installed or runtime-
tested as of this update. The unsigned installer SHA-256 is
`6B97092EF1BFE1889F1B7D5352EDC569788461CA79A1FE82FFA1658AD8DEB3C0`.
Four transcript segments appeared, but Thai wording and pitch/tone recognition were inaccurate;
this does not qualify Thai ASR. History persistence was not verified for this
sample. Overall Desktop/core acceptance remains **NOT PASSED**. See the
[dated UAT report](../verification/implementation-reports/2026-10-19-desktop-core-uat-followup.md)
and [timer report](../verification/implementation-reports/2026-10-20-live-timer-fix-uat.md).

## Participant notice default and isolated package — 2026-10-20

Per the user's request, a new Live session now initializes the participant-
notice acknowledgment as checked. The control remains visible and user-toggleable;
the system-loopback option still defaults off. `tests/callmdLiveWorkspace.test.mjs`
asserts the default and keeps Start gated by the acknowledgment and capture
capability. The focused suite passed 16/16.

The change was built and installed under app id
`dev.fung.uat.autonotice20261020`, isolated from `dev.fung.local`. The unsigned
installer at
`G:\AI-Studio\verification\2026-10-20-fung-pr80-core-uat\artifacts\FUNG_0.1.1_x64-setup.uat-autonotice-20261020.exe`
has SHA-256
`A7977A15C6E34F811C1D97885B9F57E8075DF6196C5767F45E226060DA01BFDB`; the
installed executable is SHA-256
`B1E5CD90A72B4AE752616BD382CF673EF5A6FD5796F264C5FDE44723B21DAE81`.
On the first Live view, the installed app displayed the notice checked,
loopback unchecked, and Start enabled. The system default microphone was
ONIKUMA M530. No recording was started in this run because the user has not yet
confirmed readiness to speak into the mic. The normal profile was not opened.

The previously recorded recovery and close/reopen passes still stand. This
default change does not qualify microphone signal or Thai recognition; core
acceptance remains **NOT PASSED**. No commit, tag, or release was created. See
the [dated core UAT report](../verification/implementation-reports/2026-10-19-desktop-core-uat-followup.md)
and external receipt `installed-package-notice-default-uat-20261020.json`.

## Installed recovery retest and microphone signal — 2026-10-20

The recovery visibility/idempotency fix was rebuilt from HEAD
`56c53544718989fd5429dd5071479262fab7c2ee` plus the working-tree changes,
installed from the isolated UAT-ID NSIS package, and launched from
`C:\Users\suanr\AppData\Local\Temp\fung-uat-pr80-core-20261019\installed-package-uat-20261020\fung.exe`.
The package uses `dev.fung.uat.core20261019`; the regular `dev.fung.local`
profile was not opened. The installer hash is
`9D94BDC08968D19CFE5C22E2946C48197B2FB8933AC77A529D1F45E023401FE6` and the
installed executable hash is
`F0B3393967A25CD1EAF3083FCFF9866EA1289D1594A61E48B649C723F0FB0E2F`.
Both are unsigned.

| Gate | Result | Evidence |
| --- | --- | --- |
| Interrupted-recording recovery | PASS | The main-shell recovery action adopted three orphan WAV chunks (2,304,132 bytes); recording `ac04a18a-c88c-48d5-a0b1-e97fa2820c24` became `completed` at 88,000 ms with 11 contiguous chunks and exactly one `recovery.recording_recovered` audit. SQLite `integrity_check` returned `ok`. |
| Installed-package close/reopen | PASS | After closing through FUNG's own control, the newly installed package reopened the same UAT app-id profile. Home had no interrupted-recording prompt; History retained `1:28 · completed`. |
| ONIKUMA M530 speech capture | FAIL — signal near-silent | The user confirmed speaking, but seven of eleven chunks were all-zero PCM; the maximum peak was 21 and maximum RMS 0.5 on PCM16, with no transcript segments. Windows currently enumerates `Microphone (ONIKUMA M530)` with device status `OK`; UAT preferences hold a selected mic id and `systemDeviceId=null`. Endpoint presence does not prove a usable input signal, so hardware mute/gain/driver versus capture behavior remains unresolved. No new recording was started during this read-only diagnosis. |
| Source checks | PASS | Shell tests 18/18, Rust recovery tests 10/10, frontend build, `cargo fmt --all -- --check`, and `git diff --check` passed. Shared release build outputs were restored and verified against their pre-build hashes. |

The recovery and persistence gates pass on this isolated installed build, but
core acceptance remains **NOT PASSED** because mic speech was not captured.
Thai ASR/summary quality, diarization runtime, unsigned packaging, provider and
account integrations, and smaller-window/display-scaling qualification remain
open. PR #80 is already merged; this run created no commit, tag, or release.
The detailed report and machine receipt are
[`2026-10-19-desktop-core-uat-followup`](../verification/implementation-reports/2026-10-19-desktop-core-uat-followup.md)
and `G:\AI-Studio\verification\2026-10-20-fung-pr80-core-uat\installed-package-recovery-retest-20261020.json`.

## Recovery-audit package first-launch retest — 2026-10-20

The UAT-ID NSIS `0.1.1` installer (`B1C5C7AB…F5ED2E45A`) was installed to
the isolated test directory and opened with a separate profile/output root;
the regular `dev.fung.local` profile was not opened. Startup and Home passed.
History showed 11 completed recordings, and selecting a six-second import
opened Review. The native player transitioned `paused` → `playing` → `ended`
at `0:06 / 0:06` and was closed; acoustic output was not independently
captured. In Review, Transcript showed one segment at `0:00` with no speaker
label and no edits; Summary had no linked result; Ask displayed an empty
`0 / 4,000` question field and stated that it would not call another provider
automatically. No question was submitted. Live Capture, Transcript, and Insights tabs switched; the
ONIKUMA M530 microphone was available and system loopback was off. The
participant-notice acknowledgment remained unchecked, Start was disabled, and
no capture or recovery action was performed in this retest. The copied
database integrity check returned `ok`, with the same historical recovery
event counts and no additional startup/UI-scan event.

The captured native window was `1280 × 800`. Source config sets this window
to a fixed size (`resizable: false`, minimum `1200 × 780`), so the disabled
native Size action and ineffective border drag match the current build. The
current navigation contract still requires fitting the shell to its viewport
and requalification at narrow/short sizes; this package run did not change the
viewport or display scaling, so those gates remain open.

Before any new recording, the isolated package profile and output were copied
to `G:\AI-Studio\verification\2026-10-20-fung-pr80-core-uat\package-retest-pre-crash-backup-20261020-052458`.
All 75 copied files across roaming/local/output were SHA-256 verified; the
local directory was empty. The database still reports 11 completed recordings,
49 chunks, and the same three historical recovery audit events.

The installed executable contains the expected UAT app id and the NSIS marker
`BUNDLE_TYPE_VAR_NSS`. Reversing only its three marker bytes in memory produced
the recorded companion build hash (`BE854538…6402A8830`) exactly, so package
identity is verified. No file was modified. The remaining recovery-fix runtime
test is still open because the participant-notice acknowledgment was unchecked
and no new recording was started. Core acceptance remains **NOT PASSED**; no
release was created.

## Qwen3-ASR Thai candidate pilot — 2026-10-20

The repository-pinned Qwen3-ASR and Thai CTC checkpoints are staged in an
isolated local runtime with both SHA-256 values verified. On the existing
ONIKUMA sample, chunks 2–3 passed ASR plus alignment with 29 segments and
0.121 character similarity; all-six-chunk ASR-only scored 0.097. A full-waveform
raw/denoise/normalize sweep scored 0.125/0.132/0.130, with the best result
still inadequate. The full worker failed closed because CTC cannot represent
U+0E46. Thai quality stays FAIL / OPEN, Detailed routing remains disabled, and
this single sample does not qualify Desktop acceptance. See the
[dated candidate pilot report](../verification/implementation-reports/2026-10-20-qwen-thai-asr-candidate-uat.md).

## Recovery-audit installer rebuild — 2026-10-20

The local working tree was rebuilt successfully as NSIS
`FUNG_0.1.1_x64-setup.exe` after the recovery-audit fix. The new candidate is
1,538,685,741 bytes, SHA-256
`46E8A77DC01EF6BCAB7E0B8144BD217C4DBE9CBC0541BFE3D54FA20006E71E60`, and
Authenticode reports `NotSigned`. The previous installer was preserved with
its original SHA-256. The new package has not been installed or runtime-tested;
its release target uses the default `dev.fung.local` app identity while the
isolated NSIS install uses `dev.fung.uat.core20261019`. It was not installed
or launched against the regular profile while native-window testing is paused
for Codex IAB. A separate unsigned NSIS copy was then built with the isolated
UAT identity for future recovery retest (SHA-256
`B1C5C7AB90BBAE0D2534EBFD14687C9DC8BC8C42E9A1BDF899C8691F5ED2E45A`). It has
not been installed or launched; the original release candidate was restored
and its hash verified. Package recovery-audit runtime retest remains open.
Core acceptance remains **NOT PASSED**, and no release was created.

## Live microphone and crash-recovery UAT — 2026-10-20

The isolated packaged NSIS `0.1.1` app captured a real ONIKUMA M530
microphone sample and persisted all six WAV chunks with ledger hashes matching
the files. Thai recognition was materially inaccurate. A separate 40-second
capture was deliberately interrupted; after relaunch, FUNG detected the
recording and recovered it with all five committed chunks intact. SQLite
integrity passed, and recovery reported no missing/orphan files or adopted
chunks. The packaged build emitted duplicate `interrupted_recording_found`
audit events because startup and UI refresh shared a writing scan. The source
fix now makes UI inspection read-only and the startup audit idempotent; recovery
tests pass 9/9. The fix is included in the rebuilt NSIS candidate above, but
that installer has not been installed or runtime-retested.

## Same-capture Thai ASR follow-up — 2026-10-20

Using the installed `large-v3-turbo` runtime on the existing 41.94-second mic
capture, concatenating all six chunks produced only a small improvement over
transcribing chunks separately (`0.110` vs `0.065` normalized character
similarity). A generic FUNG vocabulary hint raised the full-capture score to
`0.132`, still inadequate. Chunk 2 had a `-4.9 dBFS` peak, so low overall input
level alone does not explain the bad recognition. Only `large-v3-turbo` was
available in the checked local model locations; no alternative was downloaded.
Changing VAD threshold from 0.50 to 0.75 had negligible effect on chunks 2 and
3. Raw transcript text was not retained in the diagnostic. Thai recognition
quality remains **FAIL / OPEN**.

Codex IAB route smoke verified Home, Live tabs, History, project drawer, More,
and all Settings tabs without controlling the Windows app. Native-backed
Live/History operations show `NATIVE_UNAVAILABLE`; Account displays an
`invoke` error in browser preview and the project list is unavailable, so this
cannot verify installed-profile recordings or replace microphone/recovery
evidence.
Overall acceptance remains **NOT PASSED**: Thai transcript/summary quality,
variable stop-finalization latency, packaged diarization, signed packaging,
provider/account integrations and smaller-window/display-scaling qualification
remain open. No release was created.

See the [core UAT follow-up](../verification/implementation-reports/2026-10-19-desktop-core-uat-followup.md)
and external receipt at
`G:\AI-Studio\verification\2026-10-20-fung-pr80-core-uat\live-mic-crash-recovery-uat.json`.

## Earlier core UAT regression snapshot before live/recovery retest — 2026-10-20

Focused Desktop tests passed in the current working tree: shell 17/17, Live
15/15, History 15/15, integration 12/12, recovery 7/7, command contracts
13/13, live capture routing 4/4, recording output 3/3, and design-system tests
5/5. The direct design-system check passed with 202 tokens, 58 contrast pairs,
and 25/25 stylesheets; the production build passed with 1,820 modules.

The supplemental browser viewport capture is unqualified: a requested 390×844
capture reported 500×749 CSS pixels. The responsive matrix remains NOT RUN.
The installed isolated NSIS app is still at the Live privacy gate with the
participant acknowledgment unchecked; no recording was started. Crash-recovery
UAT remains waiting for the user, and overall acceptance remains NOT PASSED.
See the [core UAT follow-up](../verification/implementation-reports/2026-10-19-desktop-core-uat-followup.md).

## Pre-live-UAT native package and GitHub snapshot — 2026-10-20

The isolated NSIS app is confirmed running from its `installed-nsis-20261020`
path as version 0.1.1 (SHA-256 `FD7891FDE9E0F75ADC0396FC1E8807A6999D8F9804B13047B356F73B9C29B43C`, Authenticode `NotSigned`). The Live screenshot and accessibility tree show the participant-notification acknowledgment unchecked and Start disabled; no capture started. PR #80 is already merged at `b59bc321`; `origin/main` matches and merge CI run `39290542777` completed successfully. Latest release remains `v0.1.0`; `v0.1.1` points to older commit `de7fd81`. No signing certificate/private key or `signtool.exe` was found. Acceptance remains NOT PASSED pending user acknowledgment and the other release gates.
## Installed package desktop page sweep — 2026-10-20

The isolated NSIS-upgraded `0.1.1` app was reviewed at 1280×800 across Home,
Live (setup, transcript and data tabs), History/Review, Companion, project
navigation, Settings, Storage, Appearance, pairing, import and export routes.
Home and Live empty states fit; History/Files contains internal scrolling while
the shell and dock remain visible. The Live start gate correctly stayed disabled
because the per-session participant-notification acknowledgment was unchecked;
no capture began. Settings integrations remain unconfigured, pairing requires
sign-in, and the test output destination remained isolated. See the
[packaged core UAT follow-up](../verification/implementation-reports/2026-10-19-desktop-core-uat-followup.md)
and external receipt at
`G:\AI-Studio\verification\2026-10-20-fung-pr80-core-uat\nsis-upgrade-uat.json`.
GitHub confirms PR #80 and `main` at `b59bc321`; latest published release is
`v0.1.0`, while the pre-existing `v0.1.1` tag points to older commit
`de7fd81`. No local Code Signing certificate with a private key was found, so
the candidate remains unsigned. Overall acceptance remains NOT PASSED; this
pass does not create a release.

## Isolated NSIS upgrade UAT — 2026-10-20

Installed a locally built unsigned `0.1.0` baseline and upgraded it to `0.1.1`
with the same isolated FUNG app id and install directory. All 484 files in the
UAT Roaming/Local profiles matched their saved pre-upgrade SHA-256 manifest.
The installed app reopened the existing project and synthetic Review
transcript; six-second playback reached its ended state. Summary/Ask fit and
keyboard navigation passed at 1280×800 and maximized 1920×1032. The Windows
system-menu Size command was disabled, so smaller custom window sizes and
non-default display scaling remain unqualified. Crash recovery, signed
packaging, provider/account integration and Thai transcription/summary quality
also remain open. Crash-recovery capture was not started because the isolated
Live screen's per-session participant-notification acknowledgment was unchecked.
See the [dated core UAT follow-up](../verification/implementation-reports/2026-10-19-desktop-core-uat-followup.md).

## Wireframe, wireflow and user-flow reconciliation — 2026-10-16

The [current Studio flow contract](../design/2026-10-16-desktop-navigation-and-flows.md)
maps five Desktop surfaces, overlays, capture guards, 18 journeys and Mobile/Web
handoffs. Indexes now identify the current dashboard/bottom dock and retain the
September sidebar and P1–P4 boards as historical layout references.

The two architecture citation review findings are repaired: the original file
digest and UTF-8 chunk digest are named separately, and locator offsets specify
Unicode scalar units, exclusive end and page/document/line bases. UI repair
removes the legacy action tile above Live/Review, routes shell export through
explicit Review selection, fixes Output card theme contrast, adds Settings
keyboard/modal behavior, removes nested main/modal semantics and misleading
technical copy, and removes the Mobile Graph search control with no handler.
Browser Desktop status remains unavailable when no native bridge is present.

Import now explains a missing native bridge and catches picker/project-creation
failures. Pairing loads its overlay without depending on opening Settings first,
and supports modal keyboard navigation. The project list no longer implies
readiness from an unknown capture state.

Frontend TypeScript/Vite build and the focused 89-check CPU campaign pass.
Current browser screenshots verify navigation, unavailable/empty states, dialog
keyboard behavior and light/dark Output. This round does not rebuild a native
executable or requalify audio, private-source, device, provider, installer or
release acceptance. Detailed receipts and remaining gates are in the
[flow audit](../verification/implementation-reports/2026-10-16-wireframe-wireflow-userflow-audit.md).

## Task-first navigation and tab fit — 2026-10-19

The current IA has three primary task destinations: Home, Live meeting and
Archive. Storage location and Appearance are support destinations grouped under
More; project, Settings, Companion and window actions remain utility controls.
The Live and Archive detail tabs and Settings category navigation use bounded
wrapping grids rather than horizontal scrolling. Long transcripts and lists may
scroll inside their own reader without moving the dock or hiding page navigation.

The current sitemap is
[`2026-10-16-desktop-navigation-and-flows.md`](../design/2026-10-16-desktop-navigation-and-flows.md).
The former P1–P4 sitemap now points there and is explicitly marked historical.
Home now uses a next-meeting card, local-space summary and an AI-proposed task
pool. No calendar-event source is wired, so the meeting card reports that
calendar data is unavailable and leaves date/time, attendees and topic blank.
The task pool reads `ai_proposed` action items from local Genesis graph edges,
links each item to its source recording and sorts explicit urgency/deadline
wording before unspecified items; it does not turn a proposal into a confirmed
task. Live and Archive details use keyboard-operable tabs. The dock keeps
minimize, hide-to-tray and guarded close as separate actions. The native
rectangular Acrylic backdrop is cleared; the rounded shell keeps its own glass
surface and opaque content plane.

Focused frontend checks passed: contracts 13/13, shell 16/16, Live 13/13,
Review 11/11, output 3/3, integration 12/12 and design system 5/5. The Vite
production build, Rust format check and locked Rust compile passed. The shared
design board was regenerated from DTCG tokens and its check passed. The Codex
browser screenshot/DOM capture was blank during this pass, so visual screenshot
review, native tray interaction and click-through are not claimed. The empty
calendar state is implemented; calendar-provider data, populated task-pool
acceptance, packaged playback, device/provider and release gates remain open.

## Archive Review Summary/Ask fit — 2026-10-20

Summary and Ask now appear as separate keyboard-operable sub-tabs inside the
selected recording's Review view. The Ask card uses compact context copy and a
two-line initial question field. A native packaged UAT run at 1280×800 showed
both panels without an inner scrollbar or clipped controls; Left/Right and
Home/End navigation each selected the expected single panel. The refreshed
executable was built from PR #80 source plus local working-tree changes and
opened under the isolated UAT app id; this does not represent a release build
or installer-upgrade test. The after-change screenshot and detailed results
are in the [Desktop core UAT follow-up](../verification/implementation-reports/2026-10-19-desktop-core-uat-followup.md).
Other sizes/scaling, Thai transcript/summary quality, finalization latency,
installer upgrade, signing and account/provider gates remain open. The
installed-package crash-recovery UAT was performed and failed to reconcile the
interrupted item: startup recorded one finding but left status `recording` and
three WAV chunks outside the ledger (database integrity stayed `ok`). See the
[latest Desktop core UAT follow-up](../verification/implementation-reports/2026-10-19-desktop-core-uat-followup.md).
Overall Desktop/core acceptance remains NOT PASSED.

## Existing-profile schema recovery — upstream merged, FUNG validation in progress (2026-10-15)

FUNG issue [#41](https://github.com/Freshair129/FUNG/issues/41) reports that a
normal second desktop boot panicked with
`REL_SCHEMA_VERSION_CONFLICT` against the same persisted Genesis profile. The
earlier September diagnosis below called this fail-closed behavior for an
incompatible old database; that conclusion was superseded by the later
copied-profile reproduction and GenesisBlock recovery investigation. See the
[RCA and evidence ledger](../verification/implementation-reports/2026-10-15-issue-41-recovery-rca.md).

This focused fix pins `genesis-block-native` to the merged commit of
[GenesisBlock PR #233](https://github.com/Freshair129/GenesisBlock/pull/233),
`2cf485573d48d0e5e2ae76db647ec4c4dee543c3`. That upstream change rebuilds a
Windows relational projection off to the side and publishes it through SQLite's
backup transaction instead of deleting an open projection. FUNG startup also
inserts default model-provider rows only when their IDs are absent, preserving
the existing provider configuration and timestamps.

The new `existing_profile_second_open_preserves_schema_data_and_provider_configuration`
regression opens a disposable persisted profile, installs the schema, commits
project/recording/transcript rows and a customized provider, checkpoints, drops
the handle, then repeats open/install/startup seeding and compares those rows.
The focused Windows regression passed 1/1 against the merged pin; both locked
`cargo check` and `cargo build` passed. The first exact-pin PR suite exposed two
old tests that expected backup restore to preserve an identical frontier.
GenesisBlock's native restore test allows the local generation-publication
frame (`restored frontier >= source frontier`), so FUNG's restore tests now use
that bound and retain their data-integrity assertions; both pass when run alone.
The latest local full suite had 611 passes, 1 unrelated stdio timeout threshold
failure under parallel load, and 3 ignored tests; the isolated timing test passes
in 0.17s. Fresh exact-head CI for [FUNG PR #83](https://github.com/Freshair129/FUNG/pull/83)
will rerun the full suite. The actual-profile lifecycle receipts from the separate
[FUNG PR #80](https://github.com/Freshair129/FUNG/pull/80) used the earlier
`ddfc6e9` candidate and do not qualify this new pinned revision. Packaged startup,
arbitrary crash recovery and issue closure remain open.

## Reference dashboard composition — 2026-10-15

[Issue #82](https://github.com/Freshair129/FUNG/issues/82) adapts the supplied
reference into FUNG: blue/lavender hero, assistant and local project cards,
dated activity and a black bottom navigation dock. The sidebar moves into dock
disclosures. Existing actions and capture owners remain; the main CTA opens the
meeting workspace before recording starts.

Project counts use actual metadata with explicit unknown/empty/error states.
The document stays inside the viewport; main scrolls when cards stack on narrow
windows. Shell 15/15, integration 6/6 and frontend build passed. Browser design QA
covered reference/responsive sizes, navigation, settings, Companion and synthetic
capture guards. See the [dashboard report](../verification/implementation-reports/2026-10-15-studio-dashboard-layout.md)
for evidence and native/release limits. Ollama/GPU were untouched.

Native debug build passed. Normal-profile startup reproduced the open #41
schema-version conflict; an isolated `dev.fung.studio-preview-20261015` preview
opened successfully for user review. Existing database was not reset. Native
visual/feature acceptance and second-boot acceptance remain unverified.

## Desktop shell viewport and scroll correction — 2026-10-15

[Issue #81](https://github.com/Freshair129/FUNG/issues/81) reproduced an extra
58px row above the titlebar: glass styling changed the absolute skip link into
a grid item and also affected fixed overlay wrappers. Named header/capture/body
regions and scoped glass stacking now keep the header at y=0 and the body within
the viewport. Main owns page scrolling; embedded review/live pages do not add a
second page scroller. Project context is a keyboard-operable disclosure, closed
initially, so rail actions fit a normal laptop window. Short windows and opened
long project details can still scroll. Narrow navigation shows all four tabs.

Shell tests passed 14/14 and the production frontend build passed. Chrome checks
covered five viewport sizes, glass/solid materials, Companion, and isolated
capture/modal fixtures. This UI patch has not replaced or qualified an installed
native app. See the [layout report](../verification/implementation-reports/2026-10-15-desktop-shell-layout.md)
for measurements, reproduction and remaining limits. Ollama/GPU were untouched.

On the user's subsequent request, a standalone native preview at `46f6c78` was
built with the current embedded frontend and opened successfully (window title
`FUNG`, nonzero handle, responding process). This is build/launch evidence; native
visual/feature and installer acceptance remain pending. The prior native7 binary
was preserved before reusing the build cache. See the layout report for receipts.

## Standalone import, playback channel, and shutdown durability — 2026-10-15

The pinned local CPU runtime completed a real 48 kHz fixture import through
FUNG's loopback API and production Whisper worker. The terminal job, transcript,
file-channel audio readback, edit, SRT/VTT/WAV export, and orderly Genesis
reopen passed; the English fixture matched 12/12 expected keywords. A native
debug app then completed the same edit/export flow through the UI, closed via
`CloseMainWindow`, and showed the edited transcript and completed exports on
the second boot.

That native restart reproduced a durability defect before the fix: a UI edit
was visible and exported, but a normal window close followed by reopen read
the older transcript. Shutdown now joins the managed job worker, joins the
owned live-capture cleanup thread when available, guards duplicate exit
callbacks, and calls the pinned Genesis `Storage::save_state()` checkpoint
once. A required child
process regression exits without Rust destructors and verifies the edited
segment, accepted proposal, and audit event after reopen. An ignored manual
negative-control run without the final checkpoint observed the durable
pre-edit baseline; this is diagnostic evidence, not a required durability
contract for future Genesis versions.

Evidence and limits: [standalone readiness report](../verification/implementation-reports/2026-10-15-standalone-readiness.md),
[issue #79](https://github.com/Freshair129/FUNG/issues/79), route receipt
`standalone-acceptance-20261015-04.json`, and native receipt
`native-first-second-boot-20261015-18/receipt.json`. Native playback opened the
review flow but the selected output configuration was unsupported by the
current exact-rate/stereo/sample-format requirements; the typed error was
shown and no sound started. The error does not isolate sample rate as the only
cause. Both native boots had `localApi.running=false` and no pending jobs, so
enabled local API requests and active-job shutdown are outside this acceptance.
This does not by itself close issue #41, qualify Thai accuracy, or establish packaged/release readiness. These receipts predate the current GenesisBlock pin `2cf485573d48d0e5e2ae76db647ec4c4dee543c3`; see the recovery section above for current-pin regression evidence.


## Python runtime Dependabot remediation — 2026-10-01

The default branch had 37 open runtime alerts across the PDF parser,
Transformers candidate and optional diarization locks. This candidate raises
the parser to pypdf 6.16.1, the Detailed candidate to Transformers 5.17.0 and
Accelerate 1.15.0, and diarization to pyannote.audio 4.0.7 / Torch 2.14.0 /
TorchAudio 2.11.0. The candidate worker rejects sharded checkpoint indexes
before loading; the diarization worker passes a locally decoded 16 kHz
waveform to pyannote 4.

Local evidence: pypdf tests passed 7/7 on the target CPython 3.11.9 with its
hash-pinned wheel; the official embedded CPython 3.11.9 parser runtime staged
successfully with pypdf 6.16.1 and passed its import probe. Candidate
dependencies and ASR classes imported on CPython 3.11.9, and the local Whisper
config/processor loaded offline; the diarization runtime installed and passed
its dependency probe on CPython 3.11.9; a synthetic WAV passed through the
existing PyAV decoder into pyannote 4's waveform validation. Candidate tests
passed 4/4, diarization tests 8/8 Node and 3/3 Python, release contracts 9/9,
knowledge parser tests 7/7, and Rust tests 594 passed / 0 failed / 2 ignored.
`npm run build`, `cargo fmt --check`, and `git diff --check` passed. `pip-audit`
reported no known issues for the pypdf, Transformers/Accelerate and diarization
requirement locks. Its PyPI service skipped the local build
`torch==2.14.0+cpu`, which is outside the current GitHub advisory ranges.
The cu130 PyTorch index is now carried into both lock resolution and install;
the CUDA wheel install and GPU inference remain **NOT_RUN** on this CPU-only
verification host.

Full Transformers weight loading and transcription were **NOT_RUN** because
free physical memory was 4.3 GiB, below the 12 GiB qualification threshold.
The gated `pyannote/speaker-diarization-3.1` weights were absent from the
accessible Hugging Face cache, so real inference was also **NOT_RUN**. These
checks remain separate from the passing dependency/fixture probes; candidate
Thai accuracy and diarization/model acceptance are not claimed.

Google Drive is canceled and its active implementation was removed on
2026-09-17. Phase 4 backup truth below means the local encrypted filesystem
path only; retained Drive migration/report references are historical
provenance, not current runtime or deployment evidence.

## Qwen Thai candidate qualification — 2026-09-30

The pinned local FUNG Qwen worker processed 55/55 LOTUSDIS clips with no blank
outputs and 364 source-bounded, ordered, nonzero CTC segments. Its output
scored 48.04% WER / 40.00% CER against 72.83% / 59.55% for the same FUNG
Turbo GPU baseline; Qwen was lower on both metrics for every microphone
stratum. The consolidated local Rust suite (596 passed), Qwen worker tests
(7), Thai CTC tests (9), and Desktop production build passed. The detailed
commands and artifact hashes are in the [qualification report](../verification/implementation-reports/2026-09-30-qwen-thai-candidate.md).

Structural CTC checks passed, but the user reported transcription misses on
bt10m/bt3m and has not confirmed word-level timing placement. The local
candidate manifest records
`microphoneSpotChecks=partial-human-review` and `detailedRouting=false`, so the
Detailed route is unavailable. This is bounded local pilot evidence; it does
not qualify full-corpus accuracy, package inclusion, or release readiness.

User listening later confirmed that the five sampled mic recordings contain
the same utterance, heard as `ทาครีมแล้วก็ไปเรียนเลยอะไรเงี้ย`, and identified
Qwen transcription errors on bt10m and bt3m due to unclear audio. The official
LOTUSDIS manifest uses `อะไรอย่างนี้`; it remains unchanged. A separate
five-row sensitivity score is recorded in the qualification report. The
2026-10-01 `afftdn`/`speechnorm` experiment did not correct both misses:
`afftdn` worsened the five-clip WER/CER, while `speechnorm` tied raw and kept
both target errors. Raw remains the candidate baseline; the filtered 55-clip
Rust pilot was not run because neither transform passed the five-clip gate.
Structural timestamp checks passed, but human word-level timing approval and a
qualifying remediation remain open, so Detailed stays disabled. The updated
tests include 9 Qwen worker tests, 9 CTC tests, one PyAV integration test, 596
Rust tests, and a passing Desktop build. See the
[qualification report](../verification/implementation-reports/2026-09-30-qwen-thai-candidate.md).

## Candidate live transcript / Google Meet Agent docs — 2026-09-21

As of 2026-09-21, full M1–M5 capability was documentation only; the bounded R3 foundation was implemented and independently accepted locally.

The user selected Google Meet first and accepted API integration to improve speaker-source attribution. The proposal is indexed in [Meeting Intelligence Domains](../architecture/MEETING_INTELLIGENCE_DOMAINS.md), with detailed [live transcript](../specs/2026-09-21-live-meeting-transcription-spec.md), [knowledge evidence](../specs/2026-09-21-meeting-knowledge-evidence-spec.md), [Meeting Agent](../specs/2026-09-21-meeting-agent-participation-spec.md) and [API strategy](../decisions/2026-09-21-google-meet-agent-api-strategy.md) contracts.

| Area | Current evidence / remaining boundary |
| --- | --- |
| Live transcription | existing `CHUNK_MS=8_000`, persistent Whisper worker and committed segments; new provisional revisions/cursor/SLO are not implemented |
| Speaker identity | existing mic/system labels and optional post-meeting diarization; API participant sessions and reviewed People links are proposed |
| Knowledge | existing legacy/local and separately recording-scoped QA; selected document corpus, metric resolution and share ACL are proposed |
| Meeting participant | no Google Meet join/media/chat adapter or gateway proven by this task |
| Publication | existing external MCP remains read-only; same-room outbox, links, receipts and bounded auto-response are proposed |
| API feasibility | primary provider docs reviewed; no account, tenant, media, billing, real-room or deployed-gateway test performed |

New specs are candidate and do not close any existing real-capture, model, packaged, provider/device or release gate. The separate R3 AccountCommitFence/native SI-D8 foundation was later integrated in `85c96ed` and merged into `main` in `5809d70`; that bounded result does not activate the broader meeting-intelligence capability.

## General and Detailed transcription modes — 2026-09-26

The Desktop now exposes `ทั่วไป` and `ละเอียด` as distinct post-meeting
actions. General retains the existing committed-transcript flow and defaults
to `large-v3-turbo`; the explicit `medium` machine profile remains available.
Detailed uses a pinned local Transformers Thai candidate, reprocesses only
custodied audio chunks, and writes aligned text differences as provenance-
backed review proposals. Ambiguous spans are skipped. Accepting a proposal
creates a human-reviewed transcript revision after checking the source text,
timestamp and revision; rejecting it leaves the transcript unchanged. The
candidate cannot write the committed transcript while drafting and never
downloads or falls back to another model.

Readiness checks the candidate model files, pinned manifest and importable
dependencies. It does not load the model or establish Thai meeting accuracy.
The local candidate artifact/runtime has not been staged. No audio fixture is
present in this repository, so model-load and same-audio accuracy evidence
remain **NOT_RUN**. Native Desktop interaction, packaged runtime and release
evidence also remain **NOT_RUN**. Local validation: frontend production build,
48 focused Node tests, the candidate worker timeline fixture, formatting and
diff checks passed. Detailed Rust tests passed **8/8**; the full native suite
passed **592**, ignored **1**, and failed **1** because this host could not
create the existing Windows AppContainer profile (`0x80070002`). The Rust
source tests ran with only the protected `.venv-whisper` bundle resource
removed from the transient Tauri build config after its ACL blocked resource
scanning. Release packaging was not run.

## Isolated Thai candidate runtime — 2026-09-29

The Detailed source path now resolves an isolated Python 3.11.9 runtime with
hash-locked CPU dependencies, a transactional candidate model/manifest stage,
manifest-bound readiness checks, and low-memory offline loading through the
candidate batch worker. General/medium and live-meeting transcript workers
remain on `.venv-whisper`; the candidate runtime is excluded from Tauri
resources and Detailed remains a post-meeting draft. Candidate runtime/model
staging and exact dependency imports passed; the candidate-only Python archive
hash pin was corrected after its first fail-closed staging attempt. Source
validation passed: Python 2/2, release/resource Node 8/8, frontend build, Rust
594 passed/0 failed/2 ignored, dependency consistency, formatting and diff
checks. Rust tests used a transient empty bundle-resource override because the
isolated worktree does not contain `.knowledge-parser-runtime`; tracked Tauri
configuration was not changed. The production model load through Rust and the
approved F:\meeting same-audio comparison passed. The Rust readiness reported
available with `accuracyQualified=false`; the candidate worker returned valid
output in 106 seconds including readiness, and direct worker timing was 76.4
seconds versus Turbo CPU int8 at 57.7 seconds. The candidate output looked more
continuous in this single clip; Turbo had several mixed-script fragments. No
reference transcript is available, so there is no Thai WER/CER or accuracy
claim.

The first hosted frontend run found that the egress source test still sliced
the old worker wrapper after the offline branch moved into the shared helper.
The runtime remained offline; the test now verifies both offline flags in the
shared helper and passes 8/8 locally. PR CI run 36598286801 passed frontend
and Rust jobs.

## Current bounded meeting-intelligence R3 foundation — 2026-09-23

The approved R3 AccountCommitFence/native SI-D8 source slice is present in the
current `main` checkout. The independent N4/G1 report records
**ACCEPTED — BOUNDED N4 LOCAL FOUNDATION** for the registered-broker fence,
deterministic cross-thread regressions, native Genesis adapter boundary and
supplemental contract checks.

The report's temporary R3/R2 absolute paths are historical custody references;
those worktrees were deleted after integration. The current root source hashes
match the R3 review-set hashes. This is not full meeting-intelligence
acceptance: M1–M5, the workflow package's own G1/G2, provider/native/real-room,
portable, release and production gates remain **NOT_RUN** or open. Integrated
source CI is now independently visible as passing run `35783285300` on
`2c2559fdd907cf94a6f38b34bbb2c6650e68a0e1`; this does not close M1–M5 gates.

## Current acceptance index — 2026-09-24

The [gap closure ledger](../verification/implementation-reports/2026-09-24-gap-closure-runtime.md)
records the approved GAP-12/GAP-01 follow-up with current runtime evidence.
Its dated results supersede older environment snapshots below. Historical
test counts, missing-runtime claims and packaged attempts are retained for
provenance; they are not acceptance of the current artifact. The architecture
continues to use one GenesisBlockDB operational boundary.

The approved operational live-worker routing correction now selects
`transcribe_live.py` for turbo/medium live requests while preserving batch
and candidate paths. Worker/profile tests passed 13/13, packaging/release
contracts 16/16, and fmt/clippy passed. Native zero-second inject probes with
turbo GPU and medium CPU each reached readiness and persisted one 1000 ms
silent chunk. Summary/export remained unavailable because there was no
transcript. This closes the bounded routing regression, not real capture,
speech accuracy, packaged click-through or release acceptance.

## Approved local meeting-intelligence implementation — 2026-09-24

The user approved implementation of M1–M5 with local behavior and
provider-neutral adapters, and explicitly deferred provider activation. The
[approved implementation plan](../plans/2026-09-24-meeting-intelligence-local-adapters.md)
records the integrated scope, verification campaign and remaining gates. The
source-frozen working tree contains v12 transcript/replay integration, bounded
live capture, local selected-knowledge operations, People profile/review,
Windows-isolated PDF parsing, local agent and persistent preview/outbox flow.
The final consolidated local campaign passed after remediation of the account-
transition races in People reads, metric computation and draft publication,
plus a refresh-failure UI invalidation gap. The independent final source review
found no remaining blocker in the examined M2 protected-plaintext paths.
Results and source hashes are recorded in the
[implementation report](../verification/implementation-reports/2026-09-24-meeting-intelligence-local-adapters.md).
The mock-browser account-lifecycle fixture also passed by clearing a cited
private draft and locking the selected vault after an auth-session change.
Native Tauri-window/accessibility and product-level external/device/release
acceptance remain open.

| Area | Current state | Boundary |
| --- | --- | --- |
| M1 revisioned transcript | Implemented in the working tree, including queue-loss intervals and catch-up from durable audio records | Native capture/device and speech-quality evidence are NOT_RUN |
| M2 local knowledge and People | TXT/Markdown plus Windows sandboxed text-PDF import, selected retrieval, exact locators, encrypted typed Actual/Budget, profile lifecycle and reviewed links are wired | Final local campaign and source review passed for protected reads/publications and refresh invalidation; Android/macOS/Linux PDF import remains fail-closed; see [completion amendment](../plans/2026-09-24-meeting-intelligence-m2-completion-amendment.md) |
| M3 local agent | Off/observe/draft flow and evidence-bound private drafts are wired | No external model/service activation |
| M4 delivery | Exact local preview/outbox and local approval are wired | No real provider send or receipt; preview approval is not dispatch |
| M5 controls | Local policy, expiry, budget and revoke controls are wired | Provider-side rate/cost/leave enforcement remains unqualified |

P0–P6 source implementation reached freeze on 2026-09-25. The consolidated
local campaign passed, including 576 Rust library tests, 17 meeting-knowledge
integration tests, all 32 registered Desktop/worker suites, TypeScript/Vite
build, all-target Rust checks, clippy and Cargo build. Knowledge extraction
passed 7/7 on Python 3.12.14/pypdf 6.10.0 and staged parser fixtures passed
7/7 under CPython 3.11.9. The mock-browser fixture verified account-change
clearing and vault locking. One Docker-backed W1 PostgreSQL case was skipped
because Docker is unavailable. Native Tauri UI/accessibility, external, device,
installed-artifact and release gates remain separate and NOT_RUN.

`0.3.6b` → `0.3.7b`: records final People/metric/draft account-lifecycle fixes,
refresh-failure UI invalidation, the passing consolidated campaign and final
independent source review; native and product-level gates remain open.

`0.3.4b` → `0.3.5b`: records the four reviewed security remediations, local
campaign, mock-browser flow and earlier source review; native UI, accessibility
and product-level acceptance remain open.

## Desktop shell truth snapshot — 2026-09-20 (historical)

At this snapshot, the desktop presentation was the Liquid Glass `DesktopShell`, not the
older fixed HUD / P rail / InstrumentRail vocabulary used by earlier progress
entries. The active shell surfaces are `home`, `live`, `review`, `output`, and
`appearance`.

- In that snapshot, the persistent sidebar was hover/focus-expandable and owned navigation plus
  bounded actions; it does not own recording start/stop.
- Recording entry remains on the Home/Live surfaces and the active capture
  strip. The native recording/runtime boundary is unchanged.
- Appearance was a dedicated main-content page for theme, material and
  transparency controls; the sidebar only navigated to it.
- `ไฟล์บันทึก` is a dedicated main-content page for the user-visible recording
  destination; it exposes the current path, writable status, native folder
  picker and reset-to-`Documents\fung` action. It is disabled while capture is
  active.
- The header owns the FUNG / QUIET ARCHIVE lockup, truthful recording status
  and profile/login CTA. Shell-level minimize/close buttons are removed;
  native OS window controls remain outside the FUNG content contract.

Local evidence for this shell delta is commit
`285566b9515c5fc83b4fde64ce8e57389f7a565a`: build, focused Desktop tests,
native custody test and WebView Home → Appearance → Live → Review → profile
click-through passed. Exact native executable click-through, installer,
clean-install and production readiness remain separate gates.

## Current Whisper model-profile qualification — 2026-09-24

The approved model-profile contract now defines `large-v3-turbo` as the
default operational model (`turbo`) and `medium` as the lower-resource
operational model. `FUNG_TRANSCRIPTION_PROFILE` remains the execution choice
(`cpu` or `gpu`); `FUNG_WHISPER_MODEL_PROFILE` selects the model. On GPU, the
`medium` model defaults to CTranslate2 `int8_float16`; on CPU it defaults to
`int8`. `large-v3` remains qualification-only and is not a desktop profile.

The staging script preserves the existing Python runtime and model
directories and records staged model revisions in the runtime manifest. The
approved 2026-09-24 closure staged pinned `large-v3-turbo` and `medium` while
retaining `small`. Real batch/live workers and VAD-disabled decoder probes
passed for turbo GPU/float16, medium CPU/int8 and medium GPU/int8_float16 with
the repository's silent WAV fixture. This proves local runtime execution;
Thai speech qualification, native real capture and packaged acceptance remain
**NOT_RUN**. Revisions, hashes and evidence boundaries are recorded in the
[closure ledger](../verification/implementation-reports/2026-09-24-gap-closure-runtime.md).

## Current FUNG meeting-transcript pipeline adaptation — 2026-09-21

The approved adaptation of the LALIN reference pipeline now uses FUNG's
existing recording/job/provenance boundaries rather than creating a parallel
`apps/api` pipeline. The first implementation slice changes the local-capture
stop path to queue `speakers.diarize` before `summary.generate` on the same
serial job engine. A missing or failed optional diarization pass remains
non-blocking: the summary still runs against the unchanged transcript, while
the diarization blocker remains visible in its own job/event.
The existing manual summary retry remains summary-only and does not rerun a
completed speaker pass.

Local source evidence for this slice: the focused Rust test passed, the full
`meeting_intel::tests` cluster passed `19/19`, the diarization packaging suite
passed `8/8`, the staging PowerShell parser passed, and `git diff --check`
passed. Meet ring-gate video evidence, context-pack/initial-prompt support,
raw-transcript correction by an LLM, real meeting inference, and packaged
click-through remain outside this slice.

The optional diarization runtime was resolved into a 97-entry hash-pinned CPU
lockfile and the embedded runtime import probe passed with `torch 2.4.1+cpu`,
`torchaudio 2.4.1+cpu`, and `pyannote.audio 3.4.0`; the gated model weights
were not fetched because no Hugging Face token/licenses were configured here.
Therefore actual pyannote inference and real-meeting speaker accuracy remain
**NOT_RUN**.

## Current live capture routing truth — 2026-09-20

The approved live-capture routing slice now exposes one selectable microphone
and one selectable Windows render-loopback output on the Live Meeting preflight
page. `live_capture_devices` enumerates the native lists and persisted choices;
`live_meeting_start` carries the optional opaque selections, revalidates them in
native code, persists the last choice, and fails closed for an explicit device
that cannot be resolved. Omitting a selection keeps the OS-default behavior;
system capture remains optional and the existing `mic`/`system` chunk and ledger
boundary is unchanged. This is source-level routing only, not per-application
OBS-style capture.

Local evidence for this slice: full Rust library `474 passed / 1 ignored`,
`test:live-capture-routing` `4/4`, `test:callmd-live` `12/12`,
`test:callmd-contracts` `13/13`, `test:callmd-integration` `6/6`, Vite build,
format check, and `git diff --check` passed. WebView click-through reached Live
Meeting and showed the source selectors, refresh control, and truthful
`NATIVE_UNAVAILABLE` browser boundary. Real Windows device enumeration,
non-default capture, selected-device WAV/ledger proof, disconnect recovery, and
restart persistence are still **NOT_RUN**; screenshots remain visual evidence
only. A native Tauri dev build also compiled and launched `fung.exe` outside the
sandbox, but the process exposed no native window handle to the desktop test
surface, so that attempt does not count as click-through evidence. The
output-destination implementation is recorded below; its real WAV-path smoke
remains a separate gate.

## Current recording output destination truth — 2026-09-20

The desktop now separates internal AppData from user-visible recording output.
The default is resolved from the native Documents directory plus `fung`, so it
does not hard-code this machine's username. The persisted current root and
known previous roots live in `recording-output.json` under AppData. New project
storage, live WAV chunks, local uploads, Zoom imports and project exports follow
the selected project root; existing projects retain their ledger-owned path.

Playback custody accepts the AppData legacy root and every persisted output
root. A deleted custom destination is reported as unavailable and does not
silently fall back to AppData. Changes are rejected while the native capture
guard is active, and the UI only chooses folders through the native picker.

Local evidence: Rust library `478 passed / 1 ignored`; focused output contract
`3/3`; Desktop shell `11/11`; Desktop integration `6/6`; live routing `4/4`;
Vite production build; `cargo fmt --all -- --check`; and `git diff --check`.
Real native output-path smoke (default `Documents\fung`, custom folder,
restart persistence, and old AppData playback) is **NOT_RUN**. Screenshots are
visual gate evidence only.

## Current Status

The 2026-10-16 native debug screen UAT on PR #80 opened all five primary
Desktop surfaces, the Project/More/Companion/Pairing/Settings overlays and all
seven Settings sections in an isolated app-data profile; the Genesis shutdown
checkpoint passed. The 2026-10-17 follow-up transcribed an offline synthetic
Thai fixture on CPU, built and clean-installed the 1.44 GiB unsigned NSIS
package in a separate temporary directory, verified the bundled model hash,
and launched the packaged app against the same empty test profile. Native app
import/Review/output-chooser clicks remain NOT_RUN because the computer-use
window inventory exposed no app window. Supabase pairing, provider acceptance,
upgrade install and interactive packaged UI remain open. See the [native screen
UAT report](../verification/implementation-reports/2026-10-16-desktop-native-uat.md).

FUNG has a working desktop-first foundation and a routed Live Meeting core. Sprint 4 adds an independently default-off connector and operator workflow for controlled read-only document and CRM lookup: local stdio registration, exact evidence/field preview, per-call approval, cancel/revoke, sanitized result provenance, and local history. The 2026-10-15 standalone campaign completed real CPU/int8 Whisper transcription through the production loopback import route using the pinned `large-v3-turbo` model, followed by transcript correction, SRT/VTT/WAV export and orderly storage reopen. Native run 18 also passed history, manual edit, export, normal window close and second-boot readback after the shutdown checkpoint fix. On 2026-10-16 the native playback worker passed an isolated local-fixture smoke on the default Scarlett Solo output: the device exposes 44.1 kHz stereo only, and a 16 kHz WAV played through resampling, paused and resumed from its current position, then reached the source duration. The smoke does not qualify playback through the native UI, a user recording, or an installed package. Native shutdown evidence covers an idle app with the local API disabled. Thai speech quality, enabled-API/in-flight writes, active-capture shutdown, forced-crash recovery, summary review and packaged application acceptance remain open. Live Meeting real-capture, device, connector and broader visual UAT remain open. The [standalone readiness report](../verification/implementation-reports/2026-10-15-standalone-readiness.md) records the earlier commands and limits; current playback evidence is the ignored hardware test in `src-tauri/src/desktop_playback.rs`.

This document separates implemented truth from planned capability.

## Initial standalone staging snapshot — 2026-10-15 (superseded)

This subsection preserves the initial staging state before production-route
and native acceptance ran. Its pending statements are historical; use the
current status above and the standalone readiness report for the final result.

The portable FUNG runtime staged CPython 3.11.9, faster-whisper 1.2.1, and
`mobiuslabsgmbh/faster-whisper-large-v3-turbo` at revision
`0a363e9161cbc7ed1431c9597a8ceaf0c4f78fcf`. The staging script exited 0 after
loading the model on CPU with `int8`. This confirms the pinned runtime and
model load locally; it does not prove a transcript can be produced.

Using the repository lockfile, `npm ci --no-audit --no-fund` completed under
Node 24.19.0/npm 11.17.0. `npm run build` passed, and four focused suites
passed 26/26: `test:recording-output` (3), `test:local-api-client` (8),
`test:web-recordings` (4), and `test:callmd-history` (11). The command logs
and exit-code summary are under
`G:\AI-Studio\verification\2026-10-15-readiness-fixes\FUNG`.

An opt-in ignored Rust test now describes the production loopback upload → job
poll → transcript/playback read path, production transcript correction and
SRT/VTT/WAV exports, and orderly reopen readback against a disposable Genesis
store. It is **implemented but not yet compiled or run**. A profile-preparation
helper and native WebDriver first/second-boot harness are prepared. The native
profile validates its Tauri identifier and confines the resolved app-data path
under Roaming. Before native launch, `preserve-route-exports.ps1` snapshots and
hashes route-produced SRT/VTT/WAV files because native re-export may rewrite
their recorded paths. The native Tauri build/UI pass and actual CPU
transcription remain open. Evidence, fixture hashes, and the exact test
contract are in the
[standalone readiness report](../verification/implementation-reports/2026-10-15-standalone-readiness.md).

This work is tracked by [issue #79](https://github.com/Freshair129/FUNG/issues/79).
It leaves the lockfile's GenesisBlockDB commit
`77e07f7b127f65a1f92cfc688ef15f322115d5f8` (v0.2.6) unchanged. The separate
[issue #41](https://github.com/Freshair129/FUNG/issues/41) crash-style schema
startup concern is not claimed as fixed; only a fresh disposable store with
orderly handle drain/reopen is in the pending test scope.

## Current truth sync (2026-09-17)

The approved committed slice (`3c6734f`) for D-MVP-02 provides minimal manual
transcript correction in the Desktop activity surface. The native path is
recording-scoped and commits the corrected segment, an accepted
`transcript_refinement_proposals` row with `manual_user_correction`, and a
`transcript.segment.corrected` audit event in one Genesis transaction. The
bounded D-MVP-05 slice now uses the existing durable `export.render` queue to
write source WAV for live chunks or source MP3 when the imported file is
already MP3. Other project-owned formats route through the bundled PyAV worker
and fail closed when its runtime or codec is unavailable. Current local
evidence is full Rust `455 passed / 1 ignored`, clippy clean, scoped fmt clean,
Node `test:job-actions` `17/17`, summary scoping `6/6`, desktop bootstrap
`10/10`, CI coverage `2/2`, traceability `1/1`, Vite build passed, and real
local worker smoke output for WAV and MP3. The release EXE build passed, the
release EXE stayed responsive outside the sandbox, and a host-level WiX MSI
build passed. The NSIS attempt did not complete; the opt-in local
import/runtime route also passed against the staged runtime.
Packaged click-through, restart persistence, real-capture/provider readiness,
device, and release gates remain open.

## Local-only closure sync (2026-09-17)

The approved local verification pass was rerun from this worktree after
installing the locked npm dependencies. `npm run build` passed; the complete
Rust library regression passed `455/455` with `1` ignored; the FUNGWIRE server
and client tests passed `17/17`; and all registered Node test suites passed,
including auth, backup/recovery, desktop bootstrap, release contracts,
external-tool contracts, job actions, summary scoping, diarization packaging,
egress, local API, web recordings, device authority, audio visualisation,
transcription fixture tests, and mobile capture. Google Drive is canceled and
is retained only as historical scope; it is not an active test suite.

The host has no production Whisper bundle. For the FUNGWIRE fake-transcription
tests only, the bundled workspace Python interpreter was placed in the ignored
`.venv-whisper` test path; this is test plumbing and is not runtime/provider or
speech-accuracy evidence. No source change was required by this recheck.

Still open after this local pass: packaged click-through, close/relaunch
artifact persistence, real microphone capture, real local Whisper/Ollama
provider execution, visual/keyboard UAT, real connector UAT, physical-device
UAT, clean-install restore, and release gates.

## Packaged verification follow-up (2026-09-17)

The release EXE build completed at `src-tauri/target/release/fung.exe`, but a
launch attempt exited immediately with code `101` and exposed no GUI stderr.
Therefore packaged click-through and restart persistence remain **OPEN**, not
PASS. The sandbox all-target bundle attempt also failed in WiX `light.exe` while
producing the MSI; a separate NSIS run reached `makensis` resource compression
but was stopped after it did not complete. No installer was executed or
installed. These results are packaging/runtime evidence only and do not change
the source/test result.

The exit `101` was reproduced in the sandbox with the diagnostic build and
root-caused to GenesisBlockDB failing to open the existing
`%APPDATA%\dev.fung.local\genesisdb\genesis.lock` with `Access is denied`.
The same release EXE stayed responsive for the observation window when run
outside the sandbox, proving the failure is harness filesystem permission, not
an application startup defect. GUI click-through and restart persistence were
not claimed because the current Computer Use surface could not target the
native FUNG window. The MSI was then built successfully outside the sandbox
using the isolated `.target-packaging` target; the installer was not executed.
The bounded D-MVP-04-L1 residual is now implemented: `list_export_artifacts`
uses `query_all` so the project-scoped inventory is not silently truncated at
the 1,000-row read ceiling; the command shape, artifact serialization, and
export writers/transcoder are unchanged. The focused Rust
`transcript_export` regression passed `16/16`, including a `ROW_CAP + 5`
artifact fixture with cross-project isolation. The current full Rust library
run reached `450 passed, 6 failed, 1 ignored`; all six failures are FUNGWIRE
transcription tests blocked by the absent actual
`.venv-whisper\\Scripts\\python.exe`. This environment-bound result does not
upgrade runtime, provider, packaged click-through, device, or release status.

## Current truth sync (2026-09-13)

Supabase (`nqnrvqnijzovkrhxslfp`) is back online (auth API responds; project
settings return 200 with the anon key) after the free-tier pause. Login is
still gated one step earlier: the Google provider is **not enabled** on the
project — `/auth/v1/authorize?provider=google` returns
`validation_failed: provider is not enabled`, and the account has no Google
OAuth client yet (Google Cloud first-run ToS not accepted). So desktop↔mobile
login/pairing UAT stays open on a dashboard-config gate, not a code gate.

PR #44 (merge `f161a1d`) closed REQ-B-08 on the web: the Account-settings
paired-device section was a literal `ยังไม่พร้อมใช้งาน` placeholder while the
Dashboard tile beside it already queried the rows. Both surfaces now read
through one `usePairedDevices` hook — same RLS-scoped query, revoke + audit
write, and reload — and separate load-error from empty (a failed query reads
"โหลดรายการอุปกรณ์ไม่สำเร็จ — ไม่ใช่ว่าไม่มีอุปกรณ์" with retry, not a false
empty list). PR #43 (`98017c7`) added the tracked brand kit under
`docs/brand-kit/` (scalable `fung-mark.svg`, `tokens.css`, README).

Later the same day the Google provider was enabled with a real OAuth client
and web login succeeded end to end — but the callback first landed on
`localhost:3000`, the **ZURI** app: FUNG and ZURI share the Supabase project,
whose Site URL is ZURI's dev server, so a redirect not on the allow-list fell
back there. Adding `https://fung-seven.vercel.app/auth/callback` to the
project's Redirect URLs fixed it (config, not code). Two harder facts surfaced
while checking what the signed-in web could show:

- **The live project's `public` schema is empty.** `information_schema`
  lists no user tables and `select … from public.devices` fails with `42P01`.
  The migrations in `supabase/migrations/` (profiles, devices, pairing,
  OAuth control plane) have never been applied to `nqnrvqnijzovkrhxslfp`.
  Auth works because `auth.users` is built in; every `profiles`/`devices`
  query the web makes fails against live. The deployed bundle predates the
  PR #44 live query, which is why it still shows a static empty-devices
  placeholder rather than the load error. Applying the migrations is an
  owner-directed infra step and remains open.
- **No audio has ever reached the cloud, and no path exists for it.**
  Supabase Storage has 0 buckets / 0 objects. Recordings live only in the
  GenesisBlockDB ledger (`recordings` + `audio_chunks`) as per-channel WAV
  slices on desktop (`live/{id}/chunks/{mic|system}-NNNNN.wav`) or `.m4a`
  segments on the phone; the only off-device copy is the E2E-encrypted Drive
  archive, which the web cannot open. `cloud_config.rs` guard-tests the
  auth-only cloud surface deliberately.

Rather than upload raw meeting audio (which would break that invariant), the
web now reads recordings from the desktop **on the same machine** over
loopback — the owner's chosen direction ("self-host the local GenesisBlockDB
as the storage"):

- `src-tauri/src/local_api.rs` replaces the old `/health`-only listener in
  `lib.rs`. Same `127.0.0.1:0` bind, hand-rolled HTTP like the mobile gateway
  (no new crate). New routes `GET /recordings` (ledger list: project name,
  duration, created, channels present) and `GET /recordings/{id}/audio`
  (stitches the selected channel's WAV slices in filename order via `hound`;
  whole-file imports are served as-is with their MIME; HTTP `Range`/206 for
  seeking; missing slices skipped and counted in `X-Fung-Missing-Chunks`).
  Every route but `/health` needs a 256-bit per-launch bearer token shown as a
  connect URL (`http://127.0.0.1:PORT/#TOKEN`) in Settings › Runtime; CORS
  reflects only the production web origin and `localhost`/`127.0.0.1` dev
  origins and answers Chrome's Private Network Access preflight. Chunk paths
  resolve through `audio_custody::resolve_chunk_path`, so a ledger row cannot
  climb out of the project directory.
- Web: `src/web/localApiClient.ts` (the frontend's one permitted `fetch`,
  refused unless the parsed hostname is loopback — checked on paste, on
  `localStorage` read-back, and on every built URL), `useLocalRecordings`,
  and the Dashboard "ไฟล์ล่าสุด" tile, which was a hard-coded "เร็วๆ นี้" and
  now separates *unconfigured* (paste the link) from *error* (open the desktop)
  from *empty*, lists recordings newest-first with a channel toggle, and plays
  them in `<audio>` (token in the query, since media elements cannot carry
  headers). `tests/egressRegister.test.mjs` now allow-lists exactly that file
  and fails on any other `fetch`, an unguarded one there, or a non-loopback
  host literal; `docs/appendices/E-egress-register.md` §1.9/§2 record the
  boundary.

Later still, on the owner's instruction, the live project was brought up to
the repo: all seven migrations plus a new
`20260913000000_backfill_profiles_for_existing_users.sql` (profiles and Google
`oauth_connections` for the two users who had signed in before the trigger
existed) were applied in order through the management API, and the three Edge
functions were deployed with `verify_jwt` on and no custom secrets. Verified on
live: 11 tables with RLS, 14 functions, the read-only block of
`supabase/tests/w1_authority_schema.sql` passes, the linter shows no critical
findings, and each function answers 401 unauthenticated and grants no CORS to
an unknown origin. Recorded migration versions are apply timestamps, so a CLI
`db push` must reconcile history first.

Applying W1 exposed that three client writes had only ever worked against the
pre-W1 grants: web and mobile revoked with `devices.delete()`, mobile
registered with `.insert()`/`.update()`, and the desktop published its
FUNGWIRE LAN endpoint with a direct `PATCH /rest/v1/devices` — all refused
once `authenticated` is SELECT-only. Fixed in the same change: a new
`src/lib/deviceAuthority.ts` is the one client path (`device-enrollment`
function, `action: "revoke"` / `"pairing_only"`), the mobile liveness check
reads `revoked_at` instead of inferring revocation from a missing row (W1
revocation is soft), and a new owner-scoped `publish_device_endpoint` RPC
(`20260913000001_…`, applied to live) replaces the PATCH in
`auth_session::broker_device_endpoint_publish`. `tests/deviceAuthority.test.mjs`
pins all of it from the client side.

The cross-device case followed on the owner's instruction without giving up
local-first: a browser on a phone cannot fetch `http://<LAN-IP>` from the
HTTPS web (mixed content), so the desktop now **serves the phone page
itself**. `set_local_api_lan` (new command, Settings › Runtime → "แชร์ให้มือถือ
(LAN)") starts a second, opt-in listener on `0.0.0.0:0` — separate from the
loopback one so it can be stopped without ending a same-machine session, and
gone when the app exits — serving the same token-gated routes plus an
embedded, self-contained page at `/` (`src-tauri/assets/local_recordings.html`:
list, channel toggle, `<audio>`; CSP pins it to its own origin; the token is
never in the page, only in the fragment the phone scans). The desktop shows a
QR of `http://<LAN-IP>:<port>/#TOKEN` (`qrcode` npm, audit clean) and the
plain URL. Rust 437/437 (three new: the page carries no token and nothing
off-origin, `lan_url` needs a LAN listener and refuses the wildcard bind, a
stopped listener releases its port); frontend build and Node suites green;
`docs/appendices/E-egress-register.md` §2 records the opt-in bind. Still to
observe on real hardware: the Windows Firewall prompt on first LAN bind and a
phone actually scanning and playing. The stitched WAV is built in memory
(~345 MB per hour of 48 kHz mono) — fine for one or two clients, not a server.

**Mobile capture was never finishing (found on the Galaxy A07, fixed the same
day).** The owner reported "no save button, cannot see the file". Driving the
installed app over `adb` reproduced it and `logcat` named it:
`Uncaught (in promise) Error: native recorder did not finalize safely`. The
shell's `stop()` polled for state `"completed"`, which `RecorderPlugin.kt`
never emits — its terminal state is `"stopped"` — so every native stop timed
out after 1 s, `finishCapture` never ran, the ledger row stayed
`status = "recording"` (that is the "กำลังบันทึก" row from 3 Sep the owner could
not open), and the next "start" resumed that same row instead of creating a
new one. Three fixes, all verified on the device: (1) `nativeRecorderSettled`
accepts the plugin's real terminal state and the poll runs 5 s, a failed stop
now lands in `recovery_required` with the reason instead of leaving the UI on
"กำลังบันทึก…" forever, and `tests/captureOrchestration.test.mjs` reads the
Kotlin `stop()` source so the two strings cannot drift again; (2) playback
was blocked by the webview CSP (`media-src` lacked `blob:`; the segment player
builds blob URLs) — `blob:` added, `http://ipc.localhost` added to
`connect-src` so Android IPC stops falling back to postMessage, and the egress
suite now checks `media-src` too; (3) the UX gap that hid all of this: the
stop control was an unlabelled icon, "งานล่าสุด" rows opened the capture
screen, and there was no place to see or play files. Now the stop reads
"หยุดและบันทึก", a "บันทึกลงเครื่องแล้ว · mm:ss" banner follows, and a new
"ไฟล์" tab lists every recording with in-place playback (shared
`useSegmentPlayback`). Observed on the A07 after the third install: stop →
banner; Files tab → the formerly stuck row now "เสร็จแล้ว" with play enabled;
play → Chromium requested audio focus for `dev.fung.local` and AudioFlinger
showed the active track, no console errors.

The owner then asked for the rest of a real recorder: no overlapping
controls, a player with transport and a playhead, and a recording waveform
that moves with the actual input like a phone voice-memo app. Delivered and
observed on the A07: (1) the plugin gained an amplitude-only `level` command
(Kotlin → `mobile_native_recorder_level` → `nativeRecorderLevel`), polled
every 80 ms while recording — 84 calls in a 7 s take — into a rolling history
drawn by `LiveWaveform` (canvas, newest-right; the web path feeds the same
history from its AnalyserNode); (2) `RecordingPlayer` reads a new
`mobile_capture_playback_manifest` (segment durations, no bytes), keeps one
`<audio>` across the sealed segments on a single global timeline, decodes
peaks per segment with WebAudio once, normalises them to the recording's own
maximum (`audioViz.normalizePeaks`, so a quiet room take still shows its
shape), and offers tap/drag seek, ±10 s, play/pause and elapsed/total — the
playhead was seen advancing 0:03 → 0:04 → 0:05 with the played part tinted;
(3) the completed capture screen shrinks its stage, embeds the player, and
puts the two actions in a grid so "อัดไฟล์ใหม่" sits above the nav; Files rows
expand into the player in place. `tests/audioViz.test.mjs` (wired into CI)
covers the level history, peak reduction/fitting/normalisation, segment
lookup and clock; Rust 438/438 with the manifest test.

**Mobile sign-in had never been possible on a phone.** With Google enabled
on the live project the owner tried it and got `auth_config_invalid`. The
native broker reads `FUNG_SUPABASE_URL` / `_ANON_KEY` from the process
environment, which the desktop fills from the repo's `.env` at startup — a
phone has neither. `native_auth::baked_value` now embeds the two public
values at compile time (`option_env!`, the same publishable pair the web
bundle already ships) as the fallback behind the environment, and
`scripts/mobile_android.ps1` loads `.env` into the build environment so the
Android core actually receives them. `resolve_configured` is unit-tested
(environment wins, blanks count as unset, nothing → the public error).
Two more walls stood behind that one, each found by reading `logcat` after
the owner's next tap: (1) the native PKCE exchange sent a form-encoded
`code=` body, which GoTrue answers with `400 bad_json` — it wants JSON
`{auth_code, code_verifier}` (probed against live: the JSON shape with a
bogus code returns `404 flow_state_not_found`, i.e. parsed and looked up) —
fixed and unit-tested; the PKCE verifier moved from sessionStorage to
localStorage because Android killed the app (`Render process kill (OOM)`)
while Chrome was up and the deep link relaunched it from scratch; (2) the
mobile webview's CSP was the desktop one, so `supabase.auth.setSession` →
`/auth/v1/user` was refused ("Failed to fetch") — `tauri.android.conf.json`
now adds exactly the project origin to `connect-src`, documented in the
egress register and pinned by the egress suite. (3) With all three fixed the browser
finished the sign-in and the app came back to the login card: Android had
killed the app while Chrome was up, the deep link cold-started it, and the
listener only subscribed to `onOpenUrl` (URLs arriving while alive) — the
launch URL sits in `getCurrent()`, which `listenForAuthCallback` now replays
once on startup. The unconsumed `fung.auth.pkce_verifier` still sitting in
the webview's localStorage was the tell. (4) Signed in at last, device registration
failed with "Failed to send a request to the Edge Function": the functions'
CORS default sent no `Access-Control-Allow-Origin`, which is right for the
desktop's native caller but wrong for the mobile webview, a browser caller
whose origin is `http://tauri.localhost`. `_shared/cors.ts` now allows that
origin by default (no ordinary web page can present it) and still requires
`ALLOWED_ORIGIN` for anything else; all three functions redeployed. The
Devices screen also gained the account card (name, e-mail, avatar) and a
sign-out button the owner asked for.

Desktop sign-in then failed in its own way: the loopback callback
`http://127.0.0.1:<port>/auth/callback` was never on the project's Redirect
URLs, so GoTrue fell back to the other app's Site URL with
`bad_oauth_state` (config: add `http://127.0.0.1:*/auth/callback`, now
recorded in `supabase/README.md`); the retry inside `LOGIN_TTL` (120 s) was
refused with `auth_request_in_progress`, which `AccountLoginPanel` rendered
as a generic `auth_start_failed` because the broker rejects `invoke` with a
plain string, not an Error — the panel now shows the broker's code verbatim. With the Redirect URL in place the same `bad_oauth_state` came back, and
probing `/auth/v1/authorize` explained it: GoTrue forwards a client-supplied
`state=` to Google verbatim (the `state` Google receives was our UUID, not
GoTrue's own), so on the way back GoTrue cannot find its flow state. The
desktop authorize URL no longer sends `state`; the loopback callback carries
only the PKCE `code`, which the pending login's verifier binds, and
`parse_callback` accepts that shape (a state, if ever present, must still
match). Unit-tested; the native flow had never been exercised against a real
provider before today.

**Speech recognition is live on this machine again (2026-09-14).** The
staged `.venv-whisper` under `D:\FUNG\` was gone and the repo copy was an
empty directory, so nothing could transcribe. `scripts/stage_whisper_runtime.ps1`
re-staged the pinned set (embedded Python 3.11.9, hash-locked wheels,
`Systran/faster-whisper-small` @ `536b0662…`) with a uv-managed CPython 3.11
as the build interpreter — and exposed a real bug in the script: under
Windows PowerShell 5.1 the model download raised a `NativeCommandError` on
huggingface_hub's stderr progress output and the run died after the wheels
installed; the download step now merges streams and judges by exit code. CPU
`int8` results with `scripts/transcribe.py`: a synthetic English sentence
transcribed verbatim in 2.9 s; the owner's own 50 s desktop recording from
2026-09-13 (7 live-meeting `mic-*.wav` chunks) transcribed in 9 s as Thai
(`languageProbability` 1.0) into 4 timed segments with confidences 0.97 /
0.92 / 0.60 / 0.43. **The GPU profile is staged too (2026-09-16):** the
11 CUDA 12 / cuDNN 9 DLLs came from NVIDIA's own pip wheels
(`nvidia-cublas-cu12` 12.9.2.10, `nvidia-cudnn-cu12` 9.26.0.51,
`nvidia-cuda-runtime-cu12` 12.9.79, downloaded with the host pip, unzipped,
and handed to `scripts/stage_gpu_runtime.ps1 -CudaSource`), so no G-Music /
Torch install is needed any more; `runtime/manifest.json` records their
SHA-256s. On the RTX 5060 Ti the same 50 s Thai recording transcribes in
1.7–1.8 s end to end (`--profile gpu`, float16, ~29× realtime; CPU int8 is
7.0 s on the same run) with segment text identical to the CPU pass. The very
first GPU process took 15 s — one-time kernel/cuDNN warm-up, not repeated.
With language auto-detection the GPU pass once guessed `en` at 0.44 and
rendered the last two short segments in English; the worker is normally
given `--language th`, which pins it. The desktop app reads
`FUNG_TRANSCRIPTION_PROFILE` from the repo `.env` (loaded generically at
startup), so `FUNG_TRANSCRIPTION_PROFILE=gpu` there switches the dev build
to the GPU worker; the key is now documented in `.env.example`. The app's
own Rust path was exercised too: `bin/live_smoke` (headless Live Meeting,
14 s real capture, ONIKUMA mic + Scarlett loopback) spawned
`transcribe_live.py --profile gpu`, the worker showed up in `nvidia-smi` as a
compute process, and the English sample played through the speakers came
back as two verbatim `[system]` segments. The smoke's Ollama summary step
returned `400 Bad Request` — a separate, pre-existing LLM configuration
issue, not part of transcription. **Root-caused and fixed the same day:**
`graph_build::resolve_available_model` falls back from a missing configured
model (`llama3.1:8b` is not installed here) to *the first tag* Ollama lists,
which on this machine is the embedding-only `bge-m3:latest`; `/api/chat`
refuses it with `"bge-m3:latest" does not support chat`. The fallback now
reads each tag's `capabilities` from `/api/tags` (present since Ollama 0.9;
absent means "assume usable") and skips anything not advertising
`completion`, keeping the configured name when nothing installed can chat.
Four unit tests pin it against a one-shot fake `/api/tags` server. Re-running
`live_smoke` on the GPU profile then produced a Thai meeting summary and a
Markdown export (`summary + export: OK`) from the transcribed English sample,
i.e. the full capture → whisper → Ollama → export chain passes on real
hardware.

**Web UI made usable on its own (2026-09-16).** Two findings first: the
production Vercel deploy (`fung-seven.vercel.app`) was still the build from
before PR #37 — its "04 / Demo-ready" section renders as mojibake, which that
PR fixed on 2 Sep — so nothing merged in the two weeks since (the
desktop-recordings tile, the auth fixes) had ever reached the public site;
and `/app` bounces every unauthenticated visitor back to the landing page,
where the only thing a signed-in browser could then do was play desktop
recordings from the same machine — the "เริ่มบันทึก" tile was a literal
"เร็วๆ นี้". The dashboard now records from the microphone in the browser
(`MediaRecorder`, WebM/Opus with an MP4 fallback for Safari), keeps the file
in that browser's IndexedDB with an honest "this browser only, nothing
uploaded" note, and lists/plays/downloads/deletes it — the download is the
hand-off to the desktop for transcription. Alongside: the landing page no
longer white-screens on a build without `VITE_SUPABASE_*` (the client is
built against a reserved `.invalid` host and the sign-in controls hide), the
public "ดู Desktop surface" link into the Tauri shell — which crashes in a
browser on unguarded IPC — is gone, `vercel.json` rewrites every non-asset
path to the SPA, and the dashboard stacks to one column at phone width.
`tests/webRecordings.test.mjs` pins the codec choice, file naming, and these
source-level guarantees. Deploying it is the owner's step: the Vercel CLI on
this machine is logged out and the Git integration evidently did not pick up
the last two weeks of merges.

**Browser recording → desktop transcript (2026-09-16).** The hand-off that
closes the web loop: the loopback API gained `POST /recordings/import`
(reads a `Content-Length` body up to 512 MB, writes it under
`<data root>/imports/web/<recording id>.<ext>`, creates a project named after
the upload and a running `transcript.transcribe` job, and runs the desktop's
own `run_import_pipeline` with a caller-chosen recording id), `GET /jobs/{id}`
(the job row, for polling) and `GET /recordings/{id}/transcript` (the
project-scoped `transcript_view`, resolved through the recording's own
project). CORS now admits `POST` with `Content-Type` and `X-Fung-Filename`.
On the web, each browser recording gets "ถอดเสียงที่ desktop" once the desktop
is connected; the dashboard remembers the desktop job on the recording in
IndexedDB, polls every 2 s, and renders the segments inline when the job
completes (and refreshes the desktop-recordings tile, where the import now
also appears). Rust tests cover body framing over a real socket, the 413,
auth/path gating, custody + job creation + polling to a settled state, and
the transcript route; Node tests pin the client's wire shape. Deployed to
production the same day as the recorder.

**Desktop ↔ phone over USB, and a silent copy failure (2026-09-16).** The
"share to phone" flow does not need Wi-Fi: with the phone on USB debugging,
`adb reverse tcp:PORT tcp:PORT` makes the desktop's loopback listener
reachable as `127.0.0.1:PORT` *on the phone*, so the phone's Chrome opens the
same connect URL the web dashboard uses and gets the desktop's own phone page
— no LAN listener, no QR, no firewall prompt. Verified on the Galaxy A07: the
page listed the desktop's three live recordings and streamed the 50 s one
(`0:04 / 0:50`, Chrome's AAudio player active). What did block the test was
the desktop's "คัดลอก" button: `navigator.clipboard.writeText` was refused
inside the webview and the handler swallowed it, so the clipboard kept its
old contents and the button never changed — the owner had to read the URL
out of the field. The button now falls back to selecting the field and the
legacy copy command, and says so when both are refused. Note for anyone
repeating this: the link only appears after "แสดงลิงก์เชื่อมต่อเว็บ", and the
UI Automation tree of the WebView2 exposes no edit controls, so there is no
way to read it from outside the app.
Verified by Rust and Node tests below; the real-browser pass on the production
web (which needs this change deployed) and Chrome's one-time "local network"
permission prompt are still to be observed on the owner's machine.

Two follow-ups from 0.2.18b are now corrected rather than left as open bugs:

- **Mobile "resume selected web recorder" is not a standing bug.** Capture
  backend is chosen in exactly one place — `begin()` via
  `acquireCaptureBackend`, which is native-first and falls to web only when
  `startNativeRecorder` reports unavailable (i.e. off-Tauri preview). There is
  no separate resume path that re-picks web. The UAT observation was the
  `dataDir` recorder bug (fixed in PR #42) reporting `available:false` at that
  moment, so capture fell to web. On a real Android device native is always
  tried first.
- **Historical Issue #41 diagnosis, superseded 2026-10-15.** The test cited here
  proves that `genesis_adapter::install` tolerates an already-current schema;
  it did not exercise Windows projection recovery after the prior process had
  persisted and closed the profile. The later disposable-profile reproduction
  and upstream GenesisBlock investigation identified a Windows projection
  replacement/replay defect. The current candidate and its still-open validation
  gates are recorded at the top of this file and in the linked RCA report.

## Current truth sync (2026-09-04)

The development machine moved: `D:\FUNG` no longer exists, and the working
tree is `C:\Users\pc\workspace\fung`. Every staged-runtime path recorded below
under `D:\FUNG\...` is historical; the whisper/CUDA runtime has not been
restaged on the new tree, so the packaged-worker evidence from 0.2.12b-0.2.13b
describes an environment that is gone. This machine now has the full local
toolchain the repo needs: rustup/cargo 1.98 (stable-msvc), VS Build Tools 2022,
and a project-local Android stack under `.toolchains/` (JDK 17, SDK platform 34,
build-tools 36.0.0, NDK 29.0.14206865, platform-tools). Windows Smart App
Control, which blocked freshly built binaries with os error 4551, is
permanently off. `cargo fmt --check`, `clippy --all-targets -D warnings`, and
`cargo test` (419/419) all pass locally.

PR #39 (merge `f6d352f`) landed the 2026-09-01 audit: the desktop shell no
longer renders fabricated data (fake five-recording library, twelve hardcoded
meters, invented activity/event rows, index-derived recording states, fake
default meeting title, `signalCards`/`runtimeStats` fictions) — every surface
now shows real segment/speaker/job/health data or an honest Thai empty state;
the three Supabase edge functions share an env-driven CORS allowlist instead of
a hardcoded wildcard; the BYOM cloud path reads an optional per-provider model
override (UI input included) with the old IDs as named defaults; the landing
page's mojibake Demo section, 404 APK links, and personal-account download URL
are fixed; ~4,600 lines of confirmed dead code were removed (13 unreferenced
assets, 2 unwired scripts, dead TS exports including the never-built "pitching"
tab); and `tests/transcribeConcatOnly.test.py` is wired into CI with the
coverage guard extended beyond `.test.mjs`. The repository is now public with
secret scanning, push protection, and Dependabot enabled (history scanned
clean; the one `glib` alert is dismissed `not_used` — it lives only in tauri's
Linux gtk chain and FUNG ships Windows+Android).

PR #40 (merge `7b37a6e`) made the Android build real again and yielded the
first physical-device render evidence: `pick_folder` is desktop-only in
tauri-plugin-dialog and is now cfg-gated in `backup.rs`/`filesystem_backup.rs`;
`minSdkVersion` is 26 so the NDK links `libaaudio` for cpal; and the two Kotlin
plugin classes the Rust core hard-requires at startup — `RecorderPlugin`
(gapless 5s AAC segments via `setNextOutputFile`, sha256 per segment, plugin
permission flow for the microphone) and `AiProfilePlugin` (sdk/arm64/RAM/
storage probe) — were reimplemented from the Rust contracts as tracked sources
under `src-tauri/mobile/android/`, synced into the generated project by
`mobile_android.ps1` on every init/build. Their originals lived only in the
gitignored `gen/android` tree and were lost with it; the crash was
`ClassNotFoundException` at launch. The rebuilt arm64 debug APK installs,
launches, and renders the mobile surface on a Galaxy A07 (Android 16) — the
0.2.11b "no physical Android device has rendered the mobile surface" gap is
closed at the render level. Later the same day, capture UAT passed on that
device end-to-end: a voice note records/lists/plays with Thailand-local
timestamps; a stranded native meeting capture (recorded before the recorder
path fix below) reconciled into canonical storage and resumed; and the
waveform moves with the actual input level. Pairing UAT stays open behind the
Supabase gate recorded below.
The desktop shell silhouette is now a plain rounded rectangle (the notched
`PANEL_PATH` let the rail and command-deck bar read as overlapping UI), long
titles truncate under the command deck, and over-tall workbench tiles scroll
instead of painting over the detail dock.

Working-tree truth beyond the merges (not yet committed as of this sync):
mobile Google login was dead end-to-end — `authFlow.ts` still invoked
`auth_begin_google_login`, a native command deliberately removed by the
native-session-broker redesign), so every login tap failed with
"command not found". It is rewritten to the phase-1 contract the tests expect:
supabase-js PKCE via `signInWithOAuth(skipBrowserRedirect)` opened in the
system browser through the opener plugin, deep-link return on
`fung://auth/callback`, and `exchangeCodeForSession`. The webview capability
gained `opener:default` (the login tap was otherwise ACL-blocked) and
`core:window:allow-start-dragging`. `fung://auth/callback` is now whitelisted
in the Supabase project's redirect URLs.

The mobile shell also had its own fabricated-data debt, found by on-device
use: `mobileStore` seeded three invented notes plus graph edges ("ประชุมทีม
เสียง 09:42–10:18" et al.) that rendered as real work, no surface listed the
project's recordings at all (the only route to one was the capture screen
immediately after recording it), the RecorderPlugin wrote segments under
`filesDir` while `mobile.rs` reconciles from the app-dir root — so a real
native capture was invisible to the ledger — and the waveform was eighteen
hardcoded bars on a CSS loop. All four are fixed on device: the seeds are
gone (with a purge migration for previously polluted localStorage), a new
`mobile_recordings_query` command lists recordings newest-first on the home
screen with an honest empty state, the recorder writes to `dataDir`
(device-verified reconcile into canonical storage), and the waveform is
driven by measured input level — web via an `AnalyserNode`, native via
`MediaRecorder.getMaxAmplitude` surfaced as `levelPercent` — and sits flat
when no real reading exists.

Two operational discoveries: (1) the desktop panicked on second boot against
the pre-September `%APPDATA%\dev.fung.local` state with
`REL_SCHEMA_VERSION_CONFLICT` (issue #41); the data root held no projects and
was reset, after which repeated boots were clean. The 2026-09-13 note below
records the then-current install-idempotency hypothesis; the later copied-profile
reproduction and GenesisBlock recovery investigation supersede it as described
at the top of this file. (2) The Supabase project (`nqnrvqnijzovkrhxslfp`) had been
auto-paused by the free tier, which removes its DNS entirely — every auth
surface fails with NXDOMAIN until it is restored; at the time of this sync the
restore itself is blocked by a Supabase-wide "Project Lifecycle Actions"
outage, so desktop↔mobile login/pairing UAT remains open behind that external
gate. GitHub Actions minutes are no longer a constraint (public repo), closing
the billing-block failure mode that silently skipped CI from 2026-08-30 to
2026-09-01 and let unformatted code merge.

## Historical truth sync (2026-08-23)

PR #16 is merged into `origin/main` at merge commit `26da78466364e479085d0aa5d7f06e24a08bd12c`. Its routing, backup-payload, and connector-timeout changes are therefore part of the current mainline. The physical Android, clean-install restore, real connector, and release gates remain open as recorded below.

The local staged runtime check is split into separate facts: `D:\FUNG\.venv-whisper\Scripts\python.exe` imports `faster-whisper` 1.2.1 and exposes the worker CLI; `D:\FUNG\.venv-whisper\models\small` contains the pinned `Systran/faster-whisper-small` revision `536b0662742c02347bc0e980a01041f333bce120`; `D:\FUNG\runtime\manifest.json` records 11 staged CUDA 12/cuDNN 9 DLLs. `scripts/smoke_gpu_standalone.ps1` passed with `C:\Windows\Media\Alarm01.wav` and `--profile gpu`; this proves the packaged worker path, not Live Meeting real-capture or device UAT.

The former Phase 4 Google Drive slice was implemented locally at this historical
snapshot. It is retained only as repository provenance; the adapter, UI, Edge
functions, provider deployment, and provider/UAT work were canceled and
removed on 2026-09-17. Local filesystem backup/restore remains the active
backup target.

The 2026-08-26 historical sync is based on `main` commit
`888adeded643f448c283c7990aabc421f71a20be`. At that historical snapshot,
focused verification passed Backup 17/17, the then-current Drive contract 6/6,
Auth 8/8, Rust Drive 16/16, TypeScript,
and the Vite production build. `cargo check` exits 0 with the same 18 retained
baseline warnings recorded by the final D-GDA6 Terra review. The W1 source
contract passes 7 checks in the current host, while its executable PostgreSQL
17 check is skipped because Docker Desktop is unavailable; this run therefore
does not replace the earlier independently recorded PostgreSQL evidence and
does not close staging, provider, device, or production gates.

## Routing and backup-payload overlay (historical snapshot, 2026-08-19; superseded)

This section preserves the pre-merge state. PR #16 was subsequently merged as recorded in the current truth sync above.

`fix/routing-predicate-and-backup-audio` is pushed and open as PR #16 with
both CI jobs green (`frontend` 27s, `rust` 6m8s). It is **not merged**, so
`main` does not yet carry any of the following.

Two reachability defects and one timeout defect are closed at source level:

- **Mobile surface on Android.** `resolveRootRoute` returned `"desktop"` for
  every Tauri runtime with no platform branch, so the APK loaded the fixed
  1280x780 desktop shell and the whole `src/mobile/` tree was unreachable on
  the device it was written for. Routing now takes an `isMobilePlatform` input
  derived from the webview user agent, and neither Tauri shell is gated on
  Supabase any more. **This is code and unit-test evidence only — no physical
  Android device has rendered the mobile surface since the change.**
- **Backup UI reachability.** All seven backup commands were called only from
  `src/web/AccountSettings.tsx`, a surface the Tauri runtime can never route
  to and where `invoke` does not exist. The controls moved to a shared
  `src/components/BackupPanel.tsx` mounted by both shells. This supersedes the
  0.2.10b claim that "Desktop AccountSettings has a labelled development/test
  UI" — no desktop AccountSettings existed when that was written.
- **Backup contents.** `run_backup_job` encrypted the Genesis bundle and
  nothing else, while every audio chunk lives as a loose file referenced by an
  absolute path; there is no Genesis blob API call anywhere in the tree. A
  "verified" archive was therefore a database-only backup. `backup_payload.rs`
  now carries the bundle plus every audio file the ledger references under the
  same authenticated envelope, records files that are unreadable or no longer
  match their capture-time digest as explicitly omitted rather than dropping
  them, and reports both counts through `BackupRunReport` / `RestoreResult`.
  Pre-container archives still restore.
- **Connector tool timeout.** `execute_stdio_tool` started its deadline before
  `spawn_stdio`, so `limits.timeout` covered process launch and handshake.
  Measured on this host, spawn was 1.34s against 48ms for the whole
  initialize/list/call exchange. Startup now has its own budget; the caller's
  timeout bounds the requested work; total stays capped by
  `MAX_MCP_EXECUTION`. This also removed a long-standing suite flake, which
  reproduced on `main` in 2 of 3 full runs.

Two bounds are now named in errors rather than hit silently: the archive
payload is capped at 2 GiB because the envelope encrypts from one in-memory
buffer, and audio chunks are enumerated per recording because GenesisBlockDB
rejects any query limit outside `1..1000` and offers no offset — a saturated
read fails closed instead of truncating.

Automated evidence on this host: Rust **238/238** across six consecutive full
runs, all eight Node suites **46/46**, `npm run build` passing. Still open and
not claimed here: physical Android render, real clean-install restore into the
approved Phase 4 roots, U9 closure, and every release gate.

## Public Desktop distribution overlay (2026-08-14)

`Freshair129/FUNG-Releases` is now the public binary-only Desktop channel. Its
v0.1.0 latest URL downloaded anonymously as 515,089,576 bytes with SHA-256
`f67a78e0b216628d19335646342eea20575d5c7b5a16cccf7daf32c6b780d414`,
matching the installer that passed local and real-hardware gates. Release
verification workflow run `31770231402` passed. The Landing cutover has a
source regression that rejects the private `Freshair129/FUNG/releases` path;
production deployment remains the final gate for this overlay.

## Desktop v0.1.0 release-candidate overlay (2026-08-14)

The isolated `codex/desktop-live-release` worktree now has a self-contained
Windows x64 CPU release candidate: portable CPython 3.11.9, pinned
`faster-whisper` 1.2.1 dependencies, pinned local `small` model, both worker
scripts, licenses, and a SHA-256 manifest. A 30.082-second real-hardware run on
the Fantech Leviosa microphone and Scarlett Solo system loopback produced 8
durable chunks and 10 transcript segments. The final NSIS candidate installed,
launched a visible `FUNG` window, and transcribed the speech fixture from its
installed runtime with 0.9988 confidence.

The final local asset is 515,089,576 bytes with SHA-256
`f67a78e0b216628d19335646342eea20575d5c7b5a16cccf7daf32c6b780d414`.
The production-style browser gate renders the version, approximate 491 MB
size, unsigned SmartScreen notice, and stable latest-release URL with zero
console errors. GitHub upload/hash equality and Vercel production promotion
remain publication gates and are not claimed by this pre-tag record.

## Phase 3 post-merge overlay (2026-08-12)

The Phase 3 follow-up is merged into `main` at `cea2d93` (PR #10), keeping the
routed Live Meeting and external-retrieval surfaces intact while adding the
scoped Python worker hardening. Automated evidence is Rust `195/195`, Python
concat `5/5`, mobile `4/4`, auth `5/5`, design-system `2/2`, and TypeScript/Vite
build passing. Post-merge GitHub CI run `31609642060` passed for frontend and
Rust. Real provider/device UAT and release/product gates remain open; this
overlay does not promote Phase 3 to fully release-ready.

## Implemented

| Area | Current Truth |
| --- | --- |
| Tauri v2 scaffold | Present with Rust backend and React/Vite frontend. |
| Frontend build | `npm run build` passed. |
| Rust check | `cargo check` passed. |
| SQLite WAL | Backend initializes SQLite with WAL, foreign keys, and busy timeout. |
| Local API | Basic loopback `/health` API path exists. |
| Developer workflow MCP | A stdio MCP adapter exposes a fixed synthetic import → transcribe → edit/export → Genesis reopen acceptance and recent per-stage timings. It is local developer tooling, separate from the FUNG product MCP surface. |
| CLI | `fung-cli` smoke path exists and confirms WAL setting. |
| Contracts | API, MCP, CLI, GenesisBlockDB, job model, and SQLite schema files exist. |
| Layout RCA fix | Signals are inside the panel; `.fab-signals` removed. |
| Design direction | Skeuomorphic material implemented in UI and docs. |
| Live Meeting UI | `LiveMeetingPanel` renders source-aware transcript, current topic, local Knowledge Base question, and post-meeting summary surfaces. |
| Transcript correction/audit | Desktop activity rows provide a minimal recording-scoped text correction control; the native command preserves accepted refinement provenance and a local audit event. |
| Live capture/transcript route | Rust capture and long-lived whisper worker route microphone plus optional system audio into durable chunks and live transcript events. |
| Local meeting intelligence | Topic tracking and manual questions search stored transcript/knowledge graph while keeping source citations. |
| Post-meeting package | Overview, timeline/key points, decisions/actions, provenance rows, and Markdown export are implemented in `meeting_intel.rs`. |
| Live Meeting entry | Both the P1 card and fixed microphone rail open the real P1 `live-capture` panel; the rail path has a source regression test. |
| External retrieval contract | Rust DTOs define non-secret connectors, three read-only capabilities, suggestion/preview/run/sanitized-result states, and stable errors; the pure trust module stays separate from sibling transport/command modules. |
| External retrieval persistence | Genesis schema v9 extends connector metadata and registers grants, previews, runs, and sanitized results through the normal adapter path. |
| External retrieval trust foundation | Default-deny grant policy, canonical preview hash, exact field minimization, zeroized OS-keyring lifecycle, connector disconnect/revoke, typed Genesis audit payloads, and hostile-result sanitization are implemented and tested. |
| External retrieval backend | Allowlisted stdio MCP `2025-11-25` initialize/list/call, bounded process I/O, timeout/cancel/cleanup, durable one-time execution, all eight planned Tauri commands, and document/CRM fixture execution are implemented behind default-off `FUNG_EXTERNAL_MEETING_TOOLS=1`. |
| External retrieval operator UI | `ExternalMeetingToolsPanel` is embedded in Live Meeting behind default-off `VITE_FUNG_EXTERNAL_MEETING_TOOLS=1` with connector list/register/disconnect, exact field and transcript-evidence selection, preview/deny/approve, running/cancel, meeting-scope revoke, sanitized result, inert source references, policy/evidence/time provenance, and run history. |
| Phase 4 local backup | The local filesystem path remains a development/test transport with Genesis full export → XChaCha20-Poly1305/Argon2id encryption → atomic bounded-root write, clean-target restore, and deep fixture verification. Google Drive is canceled; its prior implementation and provider gates are historical only. |
| Mobile device reconciliation | The Android `devices` row is always resolved by (current user, fingerprint); the cached `fung.device.id` is only a mirror, replaced when stale and cleared on sign-out/revocation. Supabase RLS ownership policies were rechecked and required no migration. |
| GPU runtime staging | `stage_gpu_runtime.ps1` stages FUNG-owned CUDA 12/cuDNN DLLs and writes a SHA-256 manifest. |
| GPU worker launch | The transcription subprocess resolves FUNG resources at runtime, selects an explicit CPU/GPU profile, and prepends FUNG's CUDA directory to its own `PATH`. |

## Partially Implemented

| Area | Current Truth | Gap |
| --- | --- | --- |
| Project CRUD | Backend commands exist for project creation/listing. | Needs full UI workflows and persistence QA. |
| Job model | `job_engine.rs` implements a durable serial queue, registered handlers, retries, startup adoption and explicit cancellation semantics. | Running-handler cancellation is deferred until the handler returns; current packaged interruption/reopen acceptance remains open. |
| Model providers | Seed local providers exist. | Needs provider diagnostics and real adapter execution. |
| Transcript read completeness | Closed at the source: GenesisBlockDB commit `1ff6862` adds `RelationalQuery::offset` (offset pages are ordered by the base table's primary key, so consecutive pages partition the result set), and FUNG pins that rev. `genesis_adapter::query_all` reads length-driven tables whole in `ROW_CAP`-sized pages, and every reader that used to refuse or truncate at the ceiling now reads whole: transcript view, `meeting_intel::load_segments`/`meeting_ask`/`meeting_summaries`, subtitle export, `fungwire_client::gather_segments`, audio integrity, backup inventory, recovery, diarization, graph build, and gap fill. Rust regression 419/419 includes tests proving a ROW_CAP+N recording is read whole, ordered, and unduplicated. | `capped`/`searchedRowsCapped`/`unread_recordings` fields stay in the serialized contracts for frontend stability but are truthfully never set any more; removing them (and their dormant UI notices) is cleanup, not correctness. Reads that genuinely want at most one page (single row by id, top-N) still use the single-read path. |
| Export UI | Subtitle export is real: `export.render` is a job the engine runs, `transcript_export` writes `.srt` and `.vtt` beside the recording, both are recorded in `export_artifacts`, and `list_export_artifacts` lets the shell tell the user where they landed. The same durable job now writes a deterministic `.wav` for live WAV chunks or copies an imported MP3 as `.mp3`, with typed audio artifacts; other project-owned audio routes through the bundled PyAV worker to explicit WAV/MP3 output and fails closed if decoding/encoding is unavailable. Formatting is unit-tested against the ways transcript text corrupts each format (blank lines, `<`, `-->`, zero-length cues). Segment reads page past the engine ceiling, so a long recording exports whole, cues sorted by start time. | Capped at one recording per run. The packaged app's own click-to-file round trip remains untested/open. |
| Summary/intent UI | Summary/action output pipeline and display surface exist. | Intent-specific UI and complete evidence-span review remain incomplete. |
| Live speaker attribution | Source channels map to editable `เรา`/`อีกฝ่าย` labels. | This is capture provenance, not arbitrary live multi-speaker diarization. |
| Live intelligence runtime | Topic and summary routes exist; staged Python 3.11.9 / faster-whisper 1.2.1 import succeeds outside the restricted sandbox. | Operational model staging/qualification is tracked in the current closure ledger; native capture, speech accuracy and packaged UAT remain separate gates. |
| Live Meeting entry | The fixed microphone rail now opens the real panel and its regression passes. | Current packaged-app interaction/UAT remains to be rerun after the prior bootstrap incident. |
| Audio import | `import_and_transcribe` is implemented, registered, and reachable from the desktop UI; custody copies the picked file into project storage, records checksum/byte metadata, finalizes the imported chunk, activates the project recording pointer, and persists transcript segments. | Packaged/local-runtime click-through remains open; imported transcription still needs runtime/provider evidence and does not by itself close the full model-run provenance or release gates. |
| External meeting retrieval | Backend plus operator workflow, stdio fixture transport, zero-process-before-approval, document/CRM reads, connector lifecycle, sanitized result rendering, recording-row isolation, and bounded relaunch persistence smoke are tested at unit/source/integration level. | Automated keyboard/1200×780 visual UAT, detailed connector health, artifact-wide secret scan, real-device capture-isolation UAT, summary/export review after restart, and real-connector UAT remain. |
| URL ingest | `fetch_and_transcribe`, `media_fetch_status` and `media_fetch_consent_set` are implemented, registered, and reachable from the desktop UI. A pasted http(s) link is fetched audio-only by a pinned yt-dlp worker, taken into custody, and transcribed through the same pipeline as a file import; the path is declared in the egress register §1.6 and guarded by `tests/egressRegister.test.mjs`. | Proven against a local HTTP server (`Generic` extractor) only. No real site — including YouTube — has been fetched on a device, and without the opt-in `deno` runtime YouTube is expected to fail outright. The staged runtime has never been installed on a machine here, so the readiness probe is unit-tested rather than run. yt-dlp is pinned to 2026.7.4 and the app has no update path, so extractor rot is a standing maintenance cost. |
| GPU standalone release | DLL staging and child-process isolation are implemented. | Must build and run a copied packaged bundle with a speech fixture; NVIDIA redistribution approval remains a release gate. |

## Not Implemented Yet

- Speaker diarization *qualification*. `diarize.py` ships in
  `bundle.resources`, `scripts/stage_diarization_runtime.ps1` installs the
  hash-pinned `torch`/`pyannote.audio` tree into the staged runtime, and
  `diarization_status` reports the next missing prerequisite before a worker is
  spawned. The local `speakers.diarize` path now reads only the far-side/system
  chunks, projects turns back onto the recording timeline, and preserves the
  microphone's capture-provenance label. The dependencies remain outside the
  default bundle because the tree is large and the
  `pyannote/speaker-diarization-3.1` weights are gated per user on Hugging Face.
  The embedded import probe passed, but the gated model weights were not
  fetched and no real meeting inference/device/UAT has run; speaker accuracy
  therefore remains **NOT_RUN**.
- URL ingest *at scale*. The path works, but two things are unproven and one
  is structural. Unproven: a real extractor run on a device, and the `deno`
  JS-runtime install that YouTube's signature challenges need. Structural:
  yt-dlp tracks sites that change deliberately, so a pinned version decays —
  a build six months old will fail on links a current yt-dlp handles, and
  nothing in the app tells the user that is why. Re-pinning is a lockfile
  regeneration (`stage_media_fetch_runtime.ps1 -GenerateLock`) and a release.
- Noise reduction.
- Source separation/layer generation.
- Full transcript editor and evidence marking beyond the minimal correction/audit affordance.
- Packaged audio-export click-through and close/relaunch artifact persistence.
- MCP-03 and later Product MCP feature families; MCP-02 is a source candidate under review and is not yet packaged/client-accepted.
- Full local API beyond initial health/project/job surfaces.
- Vendor-specific production connectors and all external write capabilities.

## Latest Verification Evidence

| Check | Result |
| --- | --- |
| `npm run build` | Passed on 2026-08-14 after `npm ci` restored missing local CLI binaries |
| FUNG meeting pipeline ordering | Passed: approved local-capture order queues `speakers.diarize` before `summary.generate`; Rust `meeting_intel::tests` `19/19`, new order regression `1/1`, and diarization packaging `8/8`. This is local source/contract evidence, not real-meeting UAT. |
| Optional pyannote runtime import | Passed locally: 97 hash-pinned CPU distributions staged; embedded import probe reported `torch 2.4.1+cpu`, `torchaudio 2.4.1+cpu`, `AudioMetaData=True`, and `pyannote.audio 3.4.0`. Gated model fetch and actual inference are **NOT_RUN**. |
| `cargo check` | Passed |
| `npm audit --audit-level=moderate` | Passed on 2026-08-23; current lockfile reports **0 vulnerabilities** across 84 audited dependencies. |
| SVG XML validation | Passed |
| Browser layout check | Signals parent is `.panel-glass`; floating signal count is `0` |
| Compact viewport check | `1200 x 780` rendered without body scroll |
| Live Meeting code-route inspection | `LiveMeetingPanel.tsx`, `live_meeting.rs`, and `meeting_intel.rs` route capture, transcript, topic, local search, summary, actions, and Markdown export. This is implementation evidence, not a current real-device UAT. |
| FUNG-owned CUDA runtime manifest | Passed: 11 staged CUDA 12/cuDNN DLLs present and hash-recorded. |
| Isolated CUDA provider probe | Passed: with `G-Music`, Torch, and CUDA Toolkit paths excluded, FUNG Python/CTranslate2 reported `cuda_device_count=1`. |
| Clean-path GPU transcription | Passed: FUNG transcribed `C:\Windows\Media\Alarm01.wav` with `gpu` profile while its worker `PATH` began with `D:\FUNG\runtime\cuda12\bin` and excluded G-Music/Torch/CUDA Toolkit paths. |
| Release-layout GPU transcription | Passed: the Tauri release resource layout (`target\release\.venv-whisper`, `runtime`, and `scripts`) completed the same clean-path GPU transcription smoke. |
| Rust validation | `cargo check` passed after runtime-launcher changes. |
| Live Meeting rail regression | `npm run test:desktop-bootstrap` passed 5/5; the microphone control selects P1 `live-capture` and opens `LiveMeetingPanel`. |
| External MCP trust-foundation tests | Focused Rust tests passed 14/14: policy deny/allow matrix, canonical preview hash, minimizer, keyring lifecycle, Genesis disconnect/revoke, typed audit, secret-field rejection, hostile-result sanitizer, and resource limits. |
| External MCP Sprint 4 tests | Focused Rust cluster passed 23/23: trust contracts, stdio lifecycle/allowlist, timeout/cancel/cleanup, eight-command surface, connector/keyring/grant/disconnect lifecycle, document and CRM fixture calls, one-time execution, durable sanitized result/audit, failure terminalization, and active recording-row isolation. |
| External tool frontend tests | Passed 5/5: default-off flag, exact argument minimization, UI state transitions, Thai capture-safe errors, eight-command client surface, revoke control, and Live Meeting embedding. |
| Genesis v9 migration | Focused Rust integration test passed grant → preview → run → sanitized result round trip and reinstall idempotency. |
| Full Rust library regression | Passed **217/217** on 2026-08-19 with the exact plan command (adds the Phase 4 backup-job/restore cluster); existing compiler warnings are non-failing and unrelated to this status. |
| Phase 4 backup/restore tests | Focused Rust cluster passed: export→encrypt→write→clean-restore round trip with note/graph/audio-chunk identity, wrong-secret/tamper/missing-archive/existing-target preservation, plaintext-staging boundary rejection, job-serialization guard, and fail-closed status. Node `test:backup-flow` passed 10/10 (opaque picker contract, restore confirmation gate, truthful error text) and `test:device-reconcile` passed 6/6 (ownership lookup, duplicate avoidance, stale-cache replacement, sign-out clearing). |
| Phase 4 clean-install/device gates | The real clean-install restore on the approved `D:\FUNG-Phase4-TestStorage`/`D:\FUNG-Phase4-TestRestore` roots and the physical Android/Dashboard identity check have not been run; U9 and release gates remain open. |
| Auth/mobile/design regressions | Passed auth 5/5, mobile capture 4/4, and design-system publishing 2/2. |
| Diff hygiene | `git diff --check` passed. Repository-wide `cargo fmt --check` still reports broad pre-existing formatting debt outside this scoped change. |
| Rebuilt Desktop runtime | The debug `fung.exe` launched with title `FUNG`; a close/relaunch smoke observed PID 37720 then PID 9088 and non-zero window handles, with Genesis counts unchanged (`projects=1`, `recordings=1`, `transcript_segments=13`, `audit_events=1`). Windows Graphics Capture, browser screenshot, and keyboard automation remain unavailable, so visual/keyboard UAT is still open. |
| Real connector/device diagnostics | Claude Desktop MCP registry is empty, no approved vendor endpoint/credential is configured, and `adb`/`scrcpy` are absent. The real-connector and physical-device gates remain blocked, not waived. |
| Python worker syntax | `py_compile scripts/transcribe.py` passed. |
| Current Whisper runtime availability | `py -3` reports no `faster_whisper`, while FUNG's staged `.venv-whisper` runtime imports `faster-whisper` 1.2.1, has the earlier pinned `small` model, and passes the historical standalone GPU smoke with the staged CUDA 12/cuDNN 9 bundle. The 2026-09-24 closure supersedes this historical environment snapshot: turbo/medium artifacts and standalone smoke are verified, and the native live-worker routing regression is corrected with bounded fixture proof; full application acceptance remains open. Real-capture, device, visual and connector UAT remain open. |
| D-MVP-02 correction/audit slice (2026-09-16) | Native recording-scoped correction and accepted refinement/audit provenance passed targeted Rust `2/2`; full `cargo test --manifest-path src-tauri/Cargo.toml --lib` passed `452`, with `1` ignored; `npm run test:job-actions` `16/16`, `test:summary-scoping` `6/6`, `test:desktop-bootstrap` `10/10`, and `npm run build` passed. This is local source/test/build evidence; packaged, restart, provider, device, and release gates remain open. |
| D-MVP-05 source-audio export (2026-09-16) | Existing durable `export.render` emits source WAV/MP3 artifacts and uses the bundled PyAV worker for other project-owned formats. Output is temp-file + atomic-replace so failed retries preserve the previous artifact. Targeted Rust audio tests `3/3`; full Rust `455 passed / 1 ignored`; clippy and scoped fmt passed; Node job actions `17/17`, summary scoping `6/6`, desktop bootstrap `10/10`, CI coverage `2/2`, traceability `1/1`, Vite build passed, real local WAV/MP3 codec smoke passed, release EXE build passed, host-level MSI build passed, NSIS build incomplete, release launch smoke passed outside the sandbox, and opt-in import/runtime route passed. This is local source/test/build/runtime-worker/package evidence; packaged click-through, restart, provider, device, and release gates remain open. |
| D-MVP-04-L1 export-artifact inventory (2026-09-17) | `list_export_artifacts` now reads through Genesis `query_all`, preserving project scope, newest-first ordering, command signature, and JSON shape. Focused Rust `transcript_export` tests passed `16/16`; `ROW_CAP + 5` regression and cross-project isolation passed. Full Rust is environment-partial at `450 passed / 6 failed / 1 ignored` because the actual `.venv-whisper\\Scripts\\python.exe` is absent for six FUNGWIRE transcription tests. `npm run build` and relevant Node suites passed. Runtime/provider/device/release gates remain open. |
| Loopback recordings API (0.2.20b) | Rust **434/434** on 2026-09-13 (419 prior + 15 in `local_api::tests`: request/range/origin/token parsing, open `/health` vs 401 elsewhere, 204 preflight, 405, newest-first list with channels from chunk names, in-order stitching independent of row order, whole-file import passthrough with MIME, not-found/traversal rows never followed, missing slices skipped and counted, 200/206/416 `Range`, nested-id rejection, and two real-socket tests for exact `Content-Length` and CORS grant only for allow-listed origins). `cargo clippy --all-targets -D warnings` clean. `npm run build` passed; Node `test:local-api-client` 4/4 (loopback-only parse/build), `test:egress` 8/8 with the single-file `fetch` allowance, `test:ci-coverage` 2/2, `test:diarization` 8/8. Real-browser playback against the production web is not yet observed (needs deploy). |
| Live Supabase bring-up (0.2.20b) | 8 migrations applied to `nqnrvqnijzovkrhxslfp` on 2026-09-13 (`list_migrations` shows all eight); 11 public tables all `relrowsecurity = true`; 14 functions present; `w1_authority_schema.sql` read-only posture block passed; security linter: 0 errors (INFO on server-only tables without policies, WARN on the two intentional `authenticated` SECURITY DEFINER pairing RPCs); 3 Edge functions ACTIVE v1 with `verify_jwt`, each returning 401 without a JWT and no `Access-Control-Allow-Origin` for an unlisted origin. The two write-and-rollback adversarial blocks of the SQL test were not run (read-only session). |

Screenshot artifacts from the latest UI validation:

- `output/playwright/fung-skeuo-1280x720.png`
- `output/playwright/fung-skeuo-1200x780.png`

## Next Milestones

| Milestone | Goal | Exit Criteria |
| --- | --- | --- |
| M1 Recording Core | Real long recording with chunks | Can record, stop, recover, and list chunk metadata locally. |
| M2 Audio Import/Export | File import and WAV export | Can import audio and export source/derived WAV. |
| M3 Transcription MVP | BYOM transcription job | Transcript segments saved with timestamps and provenance. |
| M4 Speaker Review | Diarization and label editing | Speakers are editable and linked to segments. |
| M5 Summary/Intent | Evidence-based AI outputs | Summary and intent cite transcript time ranges. |
| M6 MCP/CLI Completeness | Automation over same state | MCP and CLI can drive project/job/export workflows. |
| M7 Controlled Meeting Retrieval | Read-only document/CRM lookup through MCP | Suggest → preview → per-call approve, minimization, keyring, audit, sanitized result, denial/revoke/failure gates pass. |

## Known Risks

| Risk | Level | Mitigation |
| --- | --- | --- |
| Long recording data loss | High | Chunked writes, WAL state, recovery scan. |
| Model runtime instability | High | Adapter isolation, diagnostics, resumable jobs. |
| Legal/privacy misuse | High | Local-first defaults, opt-in cloud, inference labels. |
| Speaker misidentification | Medium | Editable labels, no definitive identity claims. |
| CPU/GPU overload | Medium | Queue control, pause/resume, runtime profile. |
| CUDA redistribution | High | Treat NVIDIA redistribution terms as a release gate; stage only from an approved, version-pinned source. |

## Version Diff

### `0.3.56b` → `0.3.57b`

- Record work merged to `main` from 2026-11-01 to 2026-12-03 at source/test level only;
  keep installed, hardware and owner gates open and mark open PRs as in review.

### `0.3.52b` → `0.3.53b`

- Record candidate routed playback/quarantine boundaries, reader RED and the
  isolated cooperative SDK cross-process ownership result without promoting UAT.

### `0.3.51b` → `0.3.52b`

- Record matched native Stop/hold versus immediate-destruction results and their
  independent byte/guard audit; do not promote edge-only results to full acceptance.

### `0.3.50b` → `0.3.51b`

- Record two real HDMI engine-period queries and preserved before/after guards.
- Keep smaller-period audio study NOT_RUN at minimum=default480frames; no repair
  adoption or package/release promotion.

### `0.3.49b` → `0.3.50b`

- Retain fresh baseline/direct-GetBuffer native FAIL; do not adopt the candidate.
- Record RED5/GREEN15 and source review for the legacy recovery source guard;
  source-aware recovery and both full installed audio gates remain open.

### `0.3.35b` → `0.3.36b`

- Record ec494fd installed microphone output and successful active-PID inventory.
- Reopen native acceptance after real application timing/startup failures and
  newer hosted Clippy findings; retain failed runs and withdrawn review inference.
- Record corrected system production probes while keeping installed/release gates open.

### `0.3.34b` → `0.3.35b`

Recorded installed workflow outputs, durable restart/reinstall/recovery evidence,
native alignment/inventory follow-up and remaining exact-package capture gates.

### `0.3.33v` → `0.3.34b`

- Recorded CPU capture-first decoding, post-meeting prerequisites, isolated media
  defaults and real ONIKUMA audio → CPU transcription evidence; installed-package
  and release gates remain open.

### `0.3.32v` → `0.3.33v`

- Recorded passing post-remediation Rust library tests, frontend build, and
  workflow MCP acceptance. Independent re-review remains open.

### `0.3.31v` → `0.3.32v`

- Recorded passing post-remediation Rust compile, formatting and whitespace
  checks. Test suites and independent re-review remained open.

### `0.3.30v` → `0.3.31v`

- Recorded the implementation-review remediations for MCP notifications and
  bounded job pagination. Previous candidate test results remain pre-fix.

### `0.3.29q` → `0.3.29r`

- Installed and reopened the isolated UAT-ID NSIS build with the recovery fix.
  Orphan adoption, idempotent recovery audit, SQLite integrity and History
  persistence passed. ONIKUMA speech capture remains near-silent despite the
  endpoint being present; core acceptance remains open.

### `0.3.29r` → `0.3.29s`

- Initialized the participant-notice acknowledgment as checked for each new
  Live session per the user's request, while preserving the system-loopback
  default-off behavior and Start capability gate. Focused tests passed 16/16;
  the installed isolated package showed the notice checked. A fresh spoken
  mic sample is still pending, so core acceptance remains open.

### `0.3.29d` → `0.3.29e`

- Rechecked PR #80, `main`, published release and the existing `v0.1.1` tag
  directly through GitHub. Confirmed the tested NSIS candidate is unsigned and
  no local Code Signing certificate with a private key is available.
- Recorded that Windows disables the system-menu Size action and a border drag
  did not resize the native window; smaller-window/scaling UAT remains open.

### `0.3.29c` → `0.3.29d`

- Recorded an installed-package page sweep at 1280×800 across Home, Live,
  History/Review, Companion, Settings, storage, appearance, pairing, import and
  export routes. Home and Live empty states fit; History has internal list and
  detail scrolling with the dock visible. Privacy acknowledgment remains
  user-gated, and unconfigured integrations and visual differences are recorded
  without promoting overall acceptance.
- Added three isolated packaged UI screenshots and updated the external NSIS
  UAT receipt. No recording or release was created.

### `0.3.26b` → `0.3.27b`

- Reframed primary navigation around Home/Live/Archive; grouped Storage
  location and Appearance under More; removed horizontal scrolling from page
  tabs and corrected the legacy sitemap pointer.
- Browser DOM bounds passed at 1202×884 and 820×760. Screenshot capture and
  browser input were unavailable; no visual or click-through acceptance is
  claimed. No build or tests were run.

### `0.3.27b` → `0.3.28b`

- Added the task-first Home cards and local AI-proposed task pool, tabbed Live
  and Archive details, separate minimize/tray/close controls, and clipped glass
  styling that clears rectangular native Acrylic.
- Kept upcoming-meeting data honest: no calendar source is connected, so the
  card presents an empty schedule state. Task priority currently uses explicit
  urgency/deadline wording; proposals remain unconfirmed until reviewed.
- Focused frontend suites passed 73/73; Vite build, design-system render/check,
  Rust priority-cue unit test passed 1/1; Rust format and locked Rust compile
  passed. Browser screenshot/DOM was blank;
  visual/native tray/click-through, live calendar data and release gates remain
  unverified.

### `0.3.25b` → `0.3.26b`

- Re-ran native screen UAT on PR #80 head `61940cd` in an isolated
  `dev.fung.uat.local` profile. All five primary surfaces and the Project,
  More, Companion, Pairing and Settings overlays were opened; all seven Settings
  sections rendered. The isolated profile shut down with a successful Genesis
  checkpoint.
- Focused Desktop/recording CPU checks passed `89/89`; TypeScript and Vite
  production build passed; GitHub frontend and Rust checks passed on this head.
- Pairing device read, URL-fetch dependency, provider connections, capture,
  populated Review, output writes and package/installer acceptance remain
  blocked or not run. Keep release gates open; see the [native screen UAT
  report](../verification/implementation-reports/2026-10-16-desktop-native-uat.md).

### `0.3.24b` → `0.3.25b`

- Select a stereo output rate supported by the active device and linearly
  resample source frames while keeping the review timeline in source frames.
- Reset queued audio and resampler phase across seek/pause; resume from the
  consumed playback position instead of the worker's buffered read-ahead cursor.
- Default output on this host reported only 44.1 kHz. The ignored native smoke
  played a temporary 16 kHz fixture through the production worker, then paused,
  resumed and reached the exact source duration.
- Playback unit tests passed 25/25; the hardware smoke passed 1/1; strict
  Clippy and formatting passed. Full Rust tests had 619 pass, 2 timing failures
  under parallel load and 6 ignored; both failures passed when rerun alone.
  Native UI, real-user recording, installer and release acceptance stay open.

### `0.3.23b` → `0.3.24b`

- Reconciled issue #41 documentation and regression coverage with the merged
  GenesisBlock `2cf4855` pin while preserving the PR #80 shutdown checkpoint.
- Integrated the shared token board and regenerated coverage for the current
  Studio dashboard; `DesktopStudio.css` remains a documented token migration gap.
- Frontend build, Desktop shell (15/15), design-system checks and focused Rust
  profile/persistence regressions passed; full PR CI and native/release gates remain open.

### `0.3.22b` → `0.3.23b`

Reconciled current Studio wireframes/flows and documentation ownership; repaired
citation semantics and bounded navigation/accessibility/contrast defects. Browser
and CPU evidence stays separate from native/device/provider qualification.

### `0.3.21b` → `0.3.22b`

- Pin the bounded upstream Windows projection-recovery repair for #41.
- Preserve existing model provider defaults and verify original-profile
  close/reopen without resetting data; record populated synthetic coverage.

### `0.3.20b` → `0.3.21b`

- Adapted supplied dashboard reference with real activity states, generated
  assets and fixed bottom navigation.
- Recorded responsive browser QA, focus restoration, 15 shell checks and six
  integration checks without promoting native audio/model or release acceptance.

### `0.3.19b` → `0.3.20b`

- Recorded the user's native preview launch request and successful standalone
  build/window startup at `46f6c78`, without promoting native visual, feature or
  installer acceptance from browser-only evidence.

### `0.3.18b` → `0.3.19b`

- Corrected skip-link/overlay placement, optional shell rows and nested page
  scroll ownership; constrained the live grid at narrow widths.
- Added compact rail spacing, collapsible project context and four-tab narrow
  navigation; recorded 14 shell checks, frontend build and bounded browser
  evidence without promoting native/installer acceptance.

### `0.3.17b` → `0.3.18b`

- Recorded the production 48 kHz loopback import → CPU Whisper → completed
  transcript → edit/export/reopen pass and the eight-check native first/second
  boot flow. Native playback surfaced an unsupported output configuration;
  no sound started.
- Fixed normal-close transcript durability by joining the managed job worker
  and live-capture cleanup coordinator, then checkpointing Genesis once behind
  a duplicate-exit guard. The required child-process regression validates
  edited segment, proposal and audit readback after explicit checkpoint and
  process exit. Enabled API/in-flight and active-job shutdown, forced-crash
  recovery, issue #41, Thai accuracy and packaging remain open.
- Recorded Rust focused results, the debug/native artifact hash and exact
  restart evidence in the standalone readiness report; local API was disabled
  in the native profile and Ollama/GPU were untouched.

### `0.3.16b` → `0.3.17b`

- Recorded the failed five-clip Qwen preprocessing experiment, preserved raw as
  the baseline, and kept Detailed disabled because both low-clarity misses and
  word-level timing review remain open.
- Passed the frontend production build and 26 focused import/playback/editor
  tests; added the standalone CPU runtime probe evidence and an opt-in loopback
  import/transcript/playback/edit/export/reopen acceptance test contract;
  added isolated first/second-boot harnesses and pre-native export snapshots;
  actual transcription, test compilation, and native UI acceptance remain open.

### `0.3.15b` → `0.3.16b`

- Recorded the user's same-utterance listening correction, Qwen text misses on
  bt10m/bt3m, and non-authoritative five-row reference sensitivity; timing
  review and remediation remain open.

### `0.3.14b` → `0.3.15b`

- Recorded the passing 55-clip FUNG Qwen worker, its LOTUSDIS WER/CER results,
  and consolidated local verification; five source-audio reviews remain open
  and Detailed routing stays disabled.

### `0.3.13b` → `0.3.14b`

- Recorded the 37-alert Python runtime remediation, staged dependency and
  waveform evidence, corrected the operational embedded-Python archive digest,
  and recorded the unrun model-weight acceptance gates.

### `0.3.12b` → `0.3.13b`

- Recorded passing hosted frontend and Rust CI run 36598286801 after the
  egress-test correction; Thai accuracy remains unqualified.

### `0.3.11b` → `0.3.12b`

- Recorded and corrected the stale egress-test source slice exposed by the
  first hosted frontend run; the focused local suite passes 8/8, with the PR CI
  rerun pending.

### `0.3.10b` → `0.3.11b`

- Passed the staged candidate model through Detailed readiness and the Rust
  worker, then compared one 30-second F:\meeting clip with Turbo CPU int8.
  Candidate was more continuous by qualitative inspection and slower; no Thai
  accuracy claim is made without a reference transcript.

### `0.3.9b` → `0.3.10b`

- Added and staged the isolated candidate Python runtime and hash-locked CPU
  dependencies; pinned imports and source validation passed. Production model
  load and same-audio comparison remain pending on sufficient free RAM.

### `0.3.8b` → `0.3.9b`

- Added the isolated candidate Python runtime and hash-locked CPU dependency
  stage for Detailed batch transcription; model load, same-audio comparison,
  and consolidated validation remain pending.

`0.3.6b` → `0.3.7b`: records final account-transition remediation, refresh
invalidation, consolidated local verification and independent source review;
native UI/accessibility, provider, device and release gates remain NOT_RUN.

`0.3.7b` → `0.3.8b`: adds General/Detailed post-meeting transcription modes,
separate candidate proposals and revision-checked human acceptance; source
checks pass with one existing host-dependent AppContainer test failure, while
local model-load/Thai-accuracy, native UI, packaged runtime and release
evidence remain NOT_RUN.

`0.2.38b` → `0.3.0b`: indexed the approved local M1–M5 implementation,
including untested working-tree state and explicit PDF/People/provider/device
boundaries; no acceptance gate was promoted.

`0.2.37b` → `0.2.38b`: recorded the approved resolver correction and bounded
native fixture verification; full Desktop acceptance remains open.

`0.2.36b` → `0.2.37b`: reconciled exact-HEAD CI, durable job engine and runtime
environment evidence; linked current closure ledger without promoting
native/device/release acceptance.

| Version | Change |
| --- | --- |
| 0.3.47b | Corrected routed lifecycle and desktop playback admission; reviewed test-only native payload seam and 885 library/17 integration evidence, with new audio blocked before launch by absent HDMI devices. |
| 0.3.46b | Recorded actual installed PID edge FAIL and endpoint NOT_PROVEN, export rejection, independent analysis and orderly persistence; both installed release gates remain open. |
| 0.3.45b | Recorded independently reviewed PID packet progress/cancellation corrections and local873library/17integration/12custody evidence; new isolated package is build-only, actual endpoint/PID acceptance stays open. |
| 0.3.44c | Retained the hosted short-Temp fixture failure and separated its correction from unchanged package runtime and open audio gates. |
| 0.3.44b | Recorded reviewed native runtime ownership, scoped custody failures, legacy guard cleanup and lazy project-root correction; 855 library passes/12 ignored and actual installed negative/reopen evidence remain separate from both open audio gates. |
| 0.3.32v → 0.3.33v | Recorded passing post-remediation Rust library tests, frontend build, and workflow MCP acceptance; independent re-review remains open. |
| 0.3.31v → 0.3.32v | Recorded passing post-remediation Rust compile, format and whitespace checks; tests and independent re-review remained open. |
| 0.3.30v → 0.3.31v | Patched the MCP notification and unbounded job-list findings; earlier checks are marked pre-remediation. |
| 0.3.29v → 0.3.30v | Recorded the MCP-02 source candidate and local regression evidence; independent implementation review, package/client UAT, and downstream feature nodes remain open. |
| 0.3.1b → 0.3.2b | Source-froze local M1–M5 integration, People profile/review lifecycle and Windows AppContainer/Job Object PDF parser; integrated campaign and independent review remain pending. |
| 0.2.36b | Synced current `main` with the bounded R3 foundation integration and independent bounded N4/G1 evidence; historical worktree paths are identified as custody references and broader gates remain open. |
| 0.2.35b | Recorded candidate live/knowledge/Google Meet agent documentation separately from existing runtime and unrun provider/deployment proof. |
| 0.2.34b | Clarified that the local-capture stop path alone adds speaker diarization; manual summary retry remains summary-only. |
| 0.2.33b | Added the approved FUNG adaptation slice: local-capture speaker diarization is queued before recording-scoped summary without blocking summary fallback; staged pyannote runtime/import evidence is recorded separately from gated model and real-meeting proof. |
| 0.2.32b | Recorded the selectable recording output destination, AppData/legacy custody split, dedicated UI surface and automated evidence; native output-path smoke remains open. |
| 0.2.31b | Recorded the approved live-capture device-routing implementation and automated/WebView evidence; native Windows device UAT, selected-device audio/ledger proof, and output-destination migration remain open. |
| 0.2.21b | Recorded the approved bounded D-MVP-02 working-tree slice: recording-scoped manual transcript correction, accepted refinement provenance, local audit event, inline Desktop affordance, and local verification evidence; runtime/UAT and release gates remain open. |
| 0.2.22b | Recorded bounded D-MVP-05 source WAV/MP3 export through the existing durable export queue, typed audio artifacts, truthful unsupported-format handling, and current local verification evidence; transcoding, runtime/UAT, and release gates remain open. |
| 0.2.23b | Recorded the completed D-MVP-05 bundled PyAV WAV/MP3 transcoder, packaged resource registration, real local codec smoke, and fail-closed runtime boundary; packaged click-through, restart, provider, device, and release gates remain open. |
| 0.2.24b | Recorded atomic retry-safe transcoder output, release EXE/MSI/NSIS build and launch evidence, and the opt-in local import/runtime route; live capture, packaged click-through, restart, provider, device, and release acceptance remain open. |
| 0.2.26b | Recorded the bounded D-MVP-04-L1 export-artifact inventory paging implementation, `query_all` read-path regression, and current environment-limited full-suite evidence; runtime/provider/device/release gates remain open. |
| 0.2.20b | Google login works end to end after the shared-project Redirect-URL fix (callback had landed on ZURI's `localhost:3000`). Recorded that the live `public` schema is empty (migrations never applied) and Storage has no buckets. Added the same-machine loopback recordings API (`local_api.rs`: token-gated `/recordings` + stitched/ranged `/recordings/{id}/audio`, allow-listed CORS, custody-resolved paths) and the web "ไฟล์ล่าสุด" tile with a loopback-only client pinned by the egress suite. Rust 434/434, clippy clean, build and Node suites green; real-browser pass on production pending deploy. |
| 0.2.19b | Supabase back online but login gated on the disabled Google provider (dashboard config, not code); recorded PR #44 (web paired-device list, REQ-B-08) and PR #43 (tracked brand kit); corrected two 0.2.18b follow-ups — mobile capture is native-first in the one `begin()` path (no resume-picks-web bug), and issue #41 is fail-closed on an incompatible pre-September genesisdb, not an install-idempotency bug (`install` is reboot-idempotent, test-proven). |
| 0.2.18b | Truth-synced the audit sweep (PR #39: honest desktop UI, CORS allowlist, BYOM model override, landing fixes, ~4,600 lines of dead code out, `.py` suite in CI, repo public + secret scanning/push protection/Dependabot), the Android build restoration (PR #40: cfg-gated `pick_folder`, minSdk 26, reimplemented tracked `RecorderPlugin`/`AiProfilePlugin`, rectangular shell) with first physical Galaxy A07 render, the working-tree mobile login rewrite to supabase-js PKCE + deep link with opener capability, the `D:\FUNG` → `C:\Users\pc\workspace\fung` machine move with full local toolchain, issue #41's second-boot schema conflict, and the Supabase free-tier pause/NXDOMAIN gate blocking login/pairing UAT. |
| 0.2.17b | Bumped GenesisBlockDB to main tip `79b41a3` (0.2.5): offset paging now rides mainline plus the SQL-surface/edge-projection/journal-retention work. `OpenOptions` gained `retention` (FUNG passes `None` = `frontier_only`, the prior behavior), and three frontier assertions became deltas because `open()`'s schema registrations now advance the frontier. Rust 419/419, Vite build and focused Node suites passing. |
| 0.2.16b | Closed the 1000-row read ceiling: GenesisBlockDB `1ff6862` adds primary-key-ordered offset paging, FUNG pins it, `query_all` reads length-driven tables whole, and every refusal/truncation reader now reads complete. Rust 419/419, engine relational suites green, frontend build and focused Node suites passing. |
| 0.2.15b | Truth-synced merged Google Drive/Native Broker local evidence, current focused tests, baseline warnings, and the Docker-bounded W1 verification gap. |
| 0.2.14b | Added the approved local Google Drive implementation slice: native PKCE/keyring adapter, authenticated metadata/audit function, separate Desktop UI, resumable appDataFolder transport, and digest-bound restore. Real provider, deployment, clean-install, and device proof remain open. |
| 0.2.11b | Recorded PR #16: mobile/desktop routing fix, reachable backup UI, audio-bearing backup payload, and the connector startup/timeout split. Corrected two 0.2.10b inaccuracies (desktop AccountSettings, audio import). Physical Android and clean-install restore stay open. |
| 0.2.10b | Recorded Phase 4 filesystem test backup/restore implementation and mobile device-reconciliation hardening with 217/217 Rust plus green focused Node evidence; clean-install restore and physical Android identity gates stay open. |
| 0.2.9b | Truth-synced current frontend/Rust verification, the missing local Whisper runtime, and two high npm audit findings; desktop capture/transcription and release/UAT boundaries remain distinct. (Renumbered from a parallel 0.2.7b during the Phase 4 merge; `main` had assigned 0.2.7b/0.2.8b to the Desktop release records below.) |
| 0.2.8b | Recorded the public binary-only Desktop channel, anonymous full-download equality, release workflow pass, and Landing private-repository regression. |
| 0.2.7b | Recorded the verified self-contained Desktop v0.1.0 release candidate, 30-second real-device transcript UAT, final installer hash, and remaining publication gates. |
| 0.2.5b | Recorded 195/195 full Rust regression after the Windows Python launcher fallback, expanded all-26 source-intent annotation coverage, bounded relaunch persistence evidence, and exact visual/device/real-connector blockers. |
| 0.2.6b | Recorded PR #10 merge at `cea2d93`, post-merge CI run `31609642060` passing, and the remaining real provider/device and release gates. |
| 0.2.4b | Recorded Sprint 4 connector/operator UI, eight-command and grant provenance boundary, focused frontend/backend evidence, successful dev launch, and remaining visual/restart/device/real-connector gates. |
| 0.2.3b | Recorded bounded Sprint 3 stdio execution, fixtures, isolation evidence, default-off flag, and unresolved full-suite environment failures. |
| 0.2.2b | Recorded the tested Sprint 2 policy, preview hash, minimization, keyring, disconnect/revoke, audit, and sanitizer foundation; MCP transport and UI remain explicitly unimplemented. |
| 0.2.1b | Recorded the real microphone-rail entry fix plus Sprint 1 typed external MCP and Genesis v9 foundations; runtime execution remains explicitly unimplemented. |
| 0.2.0b | Truth-synced the routed Live Meeting core and kept external MCP/CRM retrieval explicitly unimplemented. |
| 0.1.3b | Added successful release-layout GPU transcription smoke evidence. |
| 0.1.2b | Added successful clean-path GPU transcription smoke evidence. |
| 0.1.1b | Added the implemented standalone GPU runtime staging/launch path and its current verification boundary. |
| 0.1.0b | Added implementation progress truth table and next milestones. |

## Changelog

| Version | Date | Status | Summary | Commit Hash | Agent |
|---------|------|--------|---------|-------------|-------|
| 0.3.57b | 2026-12-03 | beta | Recorded merged work since 2026-11-01 (routed capture fixes, diarization add-on, meeting tasks P1–P4, voice identity P0–P3b, fixes #127–#131) as source/test verified only; installed and owner gates open; #156, #148, #152 in review. | 85c7c0e | Claude |
| 0.3.53b | 2026-10-29 | beta | Routed playback candidate and source-reader RED remain at SDK query/authority boundary; isolated cross-process SDK lock test passes, but playback/quarantine and both full installed gates remain open. | see Git history | Codex |
| 0.3.52b | 2026-10-29 | beta | Matched native stopped-client retention removes measured edges in the owned fixture, but three timeline gaps and exit101 keep the overall run FAIL; no arbitrary-PID repair or installed gate closure. | see Git history | Codex |
| 0.3.51b | 2026-10-29 | beta | Readonly exact-HDMI engine-period admission finds only480frames/10ms at current48kHz; conditional audio study NOT_RUN. Productfff68af CI succeeds; PID/full endpoint installed gates stay open. | see Git history | Codex |
| 0.3.50b | 2026-10-29 | beta | Direct acquisition and matched baseline retain native FAIL; no production adoption. Legacy recovery source guard has RED5/GREEN15 and source GO; fresh serial library902pass/14ignored follows retained Winsock10055 failure. Both installed audio gates remain open. | see Git history | Codex |
| 0.3.47b | 2026-10-27 | beta | Source GO for truthful routed metadata, desktop source guard and test-only pre-clock evidence; 885 library/17 integration and strict checks pass. Native n01 NOT_RUN at missing-device admission; no merge/tag/release. | see Git history | Codex |
| 0.3.46b | 2026-10-27 | beta | Installed f06c9f1 candidate: PID FAIL, endpoint NOT_PROVEN, actual export rejection and orderly reopen persistence; independent reanalysis agrees. No merge/tag/release. | see Git history | Codex |
| 0.3.45b | 2026-10-27 | beta | PID shared lifecycle driver has bounded RED/GREEN and independent source acceptance; local873library/12ignored,17integration,12custody and strict checks pass. New candidate build is separate from deferred actual audio; no install/merge/tag. | see Git history | Codex |
| 0.3.44c | 2026-10-27 | beta | Retained b8c1f65 hosted853pass/2fail/12ignored short-Temp failure; fixture-only correction passes local857library/17integration and32real-alias checks, production/package C unchanged; resulting hosted and audio acceptance remain separate. | see Git history | Codex |
| 0.3.44b | 2026-10-27 | beta | Native ownership/coordinator and source fences reviewed; lazy-root fault and Rust1.99 CI lint corrected; actual package C upgrade and 23 negative/reopen IPC calls pass. Broad local855/12ignored and exact-toolchain30 remain distinct from hosted full CI and both open audio gates. | see Git history | Codex |
| 0.3.36b | 2026-10-23 | beta | ec494fd installed mic output and active-PID inventory observed; native timing and partial-track reporting reopened with failed evidence retained; corrected system active/idle probes pass, final installed/release gates remain open. | working-tree | Codex |
| 0.3.35b | 2026-10-23 | beta | Installed eae669a workflow outputs and restart/reinstall/recovery verified; native clock/inventory corrections independently reviewed with hardware probes; final package and spoken mic/app isolation gates remain open. | working-tree | Codex |
| 0.3.34b | 2026-10-23 | beta | CPU decode deferred until Stop; post-meeting prerequisites and alternate media defaults corrected. Headless ONIKUMA audio produces 3 local CPU transcript segments; rebuilt installed acceptance remains open. | working-tree | Codex |
| 0.3.33v | 2026-10-20 | beta | Post-remediation Rust library tests (649 passed, 6 ignored), frontend build and workflow MCP acceptance pass; independent re-review remains open. | working-tree | Codex |
| 0.3.32v | 2026-10-20 | beta | Post-remediation Rust compile, format and whitespace checks pass; test suites and independent re-review remain open. | working-tree | Codex |
| 0.3.31v | 2026-10-20 | beta | Recorded working-tree fixes for MCP notification acceptance, bounded grant-filtered job pagination and contract metadata; no post-fix tests or independent re-review are claimed. | working-tree | Codex |
| 0.3.30v | 2026-10-20 | beta | Added Product MCP-02 source candidate evidence: loopback bridge, read/job tools, durable controls, 647 Rust tests plus frontend/workflow validation. Independent review and packaged/client acceptance remain open. | working-tree | Codex |
| 0.3.29v | 2026-10-20 | beta | Registered developer workflow MCP; pinned synthetic import → CPU transcription → edit/export → orderly Genesis reopen passed. Workflow 30.46 s, transcription 28.85 s; transcript quality remains diagnostic only. | working-tree | Codex |
| 0.3.29s | 2026-10-20 | beta | Participant notice now starts checked in every Live session per user request; loopback remains off. Focused tests 16/16; installed isolated UI confirmed the default. Mic sample awaits user readiness; core acceptance NOT PASSED. | working-tree | Codex |
| 0.3.29r | 2026-10-20 | beta | Installed UAT-ID NSIS recovery retest passes orphan adoption, idempotent audit, SQLite integrity, and History persistence; ONIKUMA speech sample remains near-silent with no transcript. Package unsigned; core acceptance NOT PASSED. | working-tree | Codex |
| 0.3.29q | 2026-10-20 | beta | Installed and opened isolated UAT-ID NSIS app; startup, History/Review and Live setup passed. Consent remained unchecked; no capture/recovery rerun. Installed executable hash differs from recorded companion build hash, leaving recovery-fix runtime verification open. | working-tree | Codex |
| 0.3.29p | 2026-10-20 | beta | Built an unsigned NSIS copy with isolated UAT app identity for recovery-audit retest while preserving/restoring the default release candidate; package not installed/launched, so runtime gate remains open. | working-tree | Codex |
| 0.3.29o | 2026-10-20 | beta | Rechecked the same full Thai capture with Qwen raw, denoise and normalization: scores remain low at 0.125/0.132/0.130; no transcript retained and Detailed remains disabled. Core UAT acceptance remains NOT PASSED. | working-tree | Codex |
| 0.3.29n | 2026-10-20 | beta | Staged and hash-verified the pinned Qwen3-ASR/Thai CTC runtime. One-sample ASR remains poor (0.097 full capture); full CTC alignment fails closed at U+0E46; Detailed routing remains disabled. | working-tree | Codex |
| 0.3.29m | 2026-10-20 | beta | Reprocessed the real mic capture with chunked/concatenated inputs, a generic vocabulary hint and three VAD thresholds. None produced usable Thai recognition; only Turbo is available locally. Thai-quality gate remains open; recovery-audit candidate is built but not installed/retested. | working-tree | Codex |
| 0.3.29l | 2026-10-20 | beta | Reprocessed the real mic capture as six chunks and one concatenated waveform with/without a generic FUNG vocabulary hint; similarity remains poor and no alternate checkpoint is local. Thai-quality gate remains open; recovery-audit candidate is built but not installed/retested. | working-tree | Codex |
| 0.3.29k | 2026-10-20 | beta | Rebuilt NSIS 0.1.1 from the local recovery-audit fix; verified installer hash and unsigned status while preserving the previous installer. The new package was not installed or runtime-retested; Codex IAB remains browser-only and core acceptance NOT PASSED. | working-tree | Codex |
| 0.3.29j | 2026-10-20 | beta | Expanded Codex IAB smoke across project drawer, More and all Settings tabs without native window control; documented browser-only Account invoke error and live insight scrolling. Source recovery audit fix remains 9/9 with package retest open; overall core acceptance NOT PASSED. | working-tree | Codex |
| 0.3.29i | 2026-10-20 | beta | Codex IAB route smoke passes without native window control; CPU/int8 Thai ASR diagnostic remains poor. Recovery audit dedupe source fix passes 9/9 tests and still needs packaged retest; signed release, integration, stop-latency and viewport gates remain open. | working-tree | Codex |
| 0.3.29h | 2026-10-20 | beta | Isolated packaged NSIS UAT passes real microphone capture/persistence and one recovery of five committed chunks. Thai recognition remains inaccurate; duplicate recovery-scan audit events, variable stop latency, unsigned release and integration/viewport gates remain open; Codex browser reports NATIVE_UNAVAILABLE. | working-tree | Codex |
| 0.3.29e | 2026-10-20 | beta | Revalidated merged PR #80/main and remote release/tag state; candidate remains unsigned with no local Code Signing certificate, and a border-drag attempt could not qualify smaller windows. Release gates remain open. | working-tree | Codex |
| 0.3.29d | 2026-10-20 | beta | Installed NSIS desktop page sweep: Home and Live empty states fit at 1280×800; History internal scroll, user-gated capture, unconfigured settings/integrations, pairing sign-in gate, and three external screenshots recorded. Overall acceptance and release remain open. | working-tree | Codex |
| 0.3.29c | 2026-10-20 | beta | Unsigned isolated NSIS 0.1.0-to-0.1.1 upgrade preserves all 484 profile files; installed Review transcript/playback and Summary/Ask pass at 1280×800 and maximized 1920×1032. Crash recovery, signing, Thai quality, integrations and smaller-window/scaling UAT remain open. | working-tree | Codex |
| 0.3.29b | 2026-10-20 | beta | Compact Summary/Ask sub-tabs pass isolated packaged Review UAT at 1280×800, including arrow/Home/End navigation; other desktop and release gates remain open. | working-tree | Codex |
| 0.3.28b | 2026-10-19 | beta | Added next-meeting empty state, local AI-proposed task pool, tabbed Live/Archive details and separate window controls; focused suites 73/73 plus frontend/Rust checks passed, visual/native tray and calendar-provider acceptance remain open. | working-tree | Codex |
| 0.3.27b | 2026-10-19 | beta | Reframed navigation around Home/Live/Archive, grouped support destinations, removed tab-bar scrolling and corrected the legacy sitemap pointer; DOM bounds checked only, screenshot/click-through unavailable. | working-tree | Codex |
| 0.3.26b | 2026-10-16 | beta | Re-ran native Desktop screen UAT on PR #80 in an isolated app-data profile; five core surfaces and seven Settings sections rendered, but device/provider, recording, populated Review and package gates remain open. | working-tree | Codex |
| 0.3.25b | 2026-10-16 | beta | Added device-rate negotiation and source-timeline resampling; local native 16 kHz-to-44.1 kHz playback plus pause/resume passed, while native UI, package and full-suite timing gates remain open. | working-tree | Codex |
| 0.3.24b | 2026-10-16 | beta | Reconciled PR #80 with main and the merged GenesisBlock pin; focused profile/persistence regressions and Desktop/design-system checks passed, full CI and native/release gates remain open. | working-tree | Codex |
| 0.3.23b | 2026-10-16 | beta | Current Studio flow/index reconciliation, citation semantics and bounded UI repairs; frontend build and 89 CPU checks passed, native/provider/device gates retained. | working-tree | Codex |
| 0.3.22b | 2026-10-15 | beta | Windows original-profile schema recovery (#41), preserved provider settings and native close/reopen evidence on the earlier Genesis candidate. | See PR #80 recovery commit; GenesisBlock PR #233 | Codex |
| 0.3.21b | 2026-10-15 | beta | Reference dashboard with real project activity, bottom dock, responsive scrolling and bounded browser QA (#82). | See PR #80 dashboard commit | Codex |
| 0.3.20b | 2026-10-15 | beta | Built and opened a native preview with the corrected frontend on user request; window startup confirmed, native visual/feature and installer acceptance pending. | 46f6c78 (preview source) | Codex |
| 0.3.19b | 2026-10-15 | beta | Corrected desktop viewport/scroll layout (#81), fixed glass skip-link/overlay stacking and made project context collapsible; 14 shell checks, frontend build and bounded browser layout inspection passed. Installed native UI and release acceptance remain open. | working-tree | Codex |
| 0.3.18b | 2026-10-15 | beta | Closed the #79 standalone import path with real CPU Whisper loopback transcription, edit/export/reopen, and native normal-close persistence; added a single Genesis checkpoint after managed writers drain. Native playback output configuration remains unsupported on this host; enabled API/in-flight and forced-crash shutdown are unverified. | working-tree | Codex |
| 0.3.17b | 2026-10-15 | beta | Recorded [issue #79](https://github.com/Freshair129/FUNG/issues/79), passed the frontend build and 26 focused tests, and prepared pinned large-v3-turbo, loopback, and isolated native acceptance evidence; actual transcription, Cargo run, and native UI acceptance remain open. | working-tree | Codex |
| 0.3.16b | 2026-10-01 | beta | Tested raw, afftdn and speechnorm on five mic clips; neither filter corrected both misses, so Detailed remains disabled. | working-tree | RWANG |
| 0.3.15b | 2026-09-30 | beta | Recorded user-reported bt10m/bt3m transcript errors and separate reference sensitivity; Detailed routing remains disabled pending timing review and remediation. | working-tree | RWANG |
| 0.3.14b | 2026-09-30 | beta | Passed the 55-clip FUNG Qwen worker and LOTUSDIS WER/CER comparison; five human audio checks remain pending, so Detailed routing stays disabled. | working-tree | RWANG |
| 0.3.11b | 2026-09-29 | beta | Passed offline Rust-worker model load and one same-audio Turbo comparison; source tests pass; Thai accuracy remains unqualified. | working-tree | RWANG |
| 0.3.10b | 2026-09-29 | beta | Staged isolated Detailed runtime/model; pinned imports and consolidated source checks passed; production worker model load and same-audio comparison await sufficient RAM. | working-tree | RWANG |
| 0.3.9b | 2026-09-29 | beta | Implemented isolated Detailed candidate runtime, pinned CPU dependencies, transactional staging and fail-closed readiness; runtime/model qualification and final tests remain pending. | working-tree | RWANG |
| 0.3.8b | 2026-09-26 | beta | Added General turbo and Detailed local Thai-candidate draft/review workflow; frontend and focused suites pass, full Rust has one AppContainer host failure, and candidate model/Thai accuracy remain NOT_RUN. | working-tree | RWANG |
| 0.3.7b | 2026-09-25 | beta | Closed People/metric/draft account-transition races and refresh invalidation gap; final local campaign and independent review passed | working-tree | RWANG |
| 0.3.5b | 2026-09-25 | beta | Closed four reviewed meeting-intelligence security findings; final local tests and source review pass; native UI/accessibility and product gates remain open | working-tree | RWANG |
| 0.3.4b | 2026-09-25 | beta | Added pinned PDF parser 7/7 result; interactive UI/accessibility and independent review remain open | working-tree | RWANG |
| 0.3.3b | 2026-09-25 | beta | Consolidated local M1–M5, People, recovery, AppContainer, native and Desktop checks passed; independent and product acceptance remain open | working-tree | RWANG |
| 0.3.2b | 2026-09-25 | beta | Source-froze approved local M1–M5, People and Windows PDF sandbox implementation; full local campaign and independent review remain pending | working-tree | RWANG |
| 0.3.1b | 2026-09-24 | beta | Recorded encrypted typed metric persistence and bounded metric selection; consolidated tests remain deferred | working-tree | RWANG |
| 0.3.0b | 2026-09-24 | beta | Indexed approved M1–M5 local implementation in progress; tests, People/PDF paths, provider/device/release gates remain open | working-tree | RWANG |
| 0.2.38b | 2026-09-24 | beta | Approved native live-worker resolver corrected and verified with focused tests and real-worker silent fixture probes | base 2c2559f; working-tree | RWANG |
| 0.2.37b | 2026-09-24 | beta | Reconciled current source/CI/runtime status and retained historical evidence boundaries. | base 2c2559f; working-tree | RWANG |
| 0.2.36b | 2026-09-23 | beta | Synced the current bounded R3 foundation and independent bounded N4/G1 evidence while preserving the broader meeting-intelligence and release boundaries. | working-tree | RWANG |
| 0.2.35b | 2026-09-21 | beta | Recorded candidate live/knowledge/Google Meet agent documentation separately from existing runtime and unrun provider/deployment proof. | working-tree | RWANG |
| 0.2.34b | 2026-09-21 | beta | Clarified local-capture-only speaker-pass enqueue and preserved summary-only manual retry behavior. | working-tree | RWANG |
| 0.2.33b | 2026-09-21 | beta | Implemented the approved FUNG meeting-transcript adaptation slice: queue optional local speaker diarization before summary, preserve non-blocking transcript fallback, and record pyannote runtime/import evidence with model fetch and real-meeting qualification still NOT_RUN. | working-tree | RWANG |
| 0.2.32b | 2026-09-21 | beta | Added the approved Whisper `large-v3-turbo` default / `medium` lower-resource profile contract, multi-model staging support, and the `large-v3` qualification-only boundary; model download and runtime evidence remain NOT_RUN. | working-tree | RWANG |
| 0.2.32b | 2026-09-20 | beta | Added selectable recording output custody, legacy playback allow-list and `ไฟล์บันทึก` surface; automated verification passed, native output-path smoke remains open. | working-tree | RWANG |
| 0.2.31b | 2026-09-20 | beta | Added approved live-capture microphone/loopback selection, persistence, native revalidation, and local/WebView evidence; real Windows device UAT remains open. | working-tree | RWANG |
| 0.2.27b | 2026-09-17 | beta | Integrated the bounded D-MVP-04-L1 export-artifact inventory fix after the Google Drive cancellation cleanup; local verification remains bounded by the documented Whisper runtime gap. | 086fcfa | Codex |
| 0.2.26b | 2026-09-17 | beta | Removed the canceled Google Drive implementation, active tests, commands, and Edge functions; retained local backup as the active Phase 4 target and marked provider/migration evidence historical. | a9f9b80 | Codex |
| 0.2.21b | 2026-09-16 | beta | Added the approved bounded D-MVP-02 recording-scoped transcript correction/audit path and recorded local Rust, Node, formatting, and build evidence; runtime/UAT, device, provider, and release gates remain open. | working-tree | Codex |
| 0.2.22b | 2026-09-16 | beta | Added bounded D-MVP-05 source WAV/MP3 export through the existing durable export queue and recorded local Rust, clippy, formatting, Node, and build evidence; transcoding, runtime/UAT, device, provider, and release gates remain open. | working-tree | Codex |
| 0.2.23b | 2026-09-16 | beta | Completed the bundled local PyAV WAV/MP3 transcoder for D-MVP-05 and recorded source/test/build/runtime-worker evidence; packaged click-through, restart, provider, device, and release gates remain open. | working-tree | Codex |
| 0.2.24b | 2026-09-16 | beta | Recorded atomic retry-safe transcoder output, release bundle/launch evidence, and the opt-in local import/runtime route; live capture, packaged click-through, restart, provider, device, and release gates remain open. | working-tree | Codex |
| 0.2.25b | 2026-09-16 | beta | Recorded the approved D-MVP-02/D-MVP-05 implementation as local commit `3c6734f`; live capture, packaged click-through, restart, provider, device, and release gates remain open. | 3c6734f22202e1ad8faf31af5a68783fb887090c | Codex |
| 0.2.28b | 2026-09-17 | beta | Re-ran the approved local verification, recorded the sandbox-only Genesis lock denial and responsive host-level EXE, and kept packaged click-through/runtime gates open. | 1b1a763 | Codex |
| 0.2.29b | 2026-09-17 | beta | Confirmed host-level WiX MSI packaging succeeds with an isolated target; NSIS remains incomplete, and the MSI was not installed or executed. | 1b1a763 | Codex |
| 0.2.20b | 2026-09-13 | beta | Web Google login works (Redirect-URL fix on the ZURI-shared project); live `public` schema found empty and Storage bucket-less; added the same-machine loopback recordings API and the web recordings tile with a loopback-only, egress-pinned client. Rust 434/434, clippy clean, build + Node suites green. | working-tree | Claude |
| 0.2.19b | 2026-09-13 | beta | Supabase online; login gated on disabled Google provider. Recorded PR #44 (web paired devices) and PR #43 (brand kit); corrected the native-first and issue-#41 characterizations from 0.2.18b. | `f161a1d` | Claude |
| 0.2.18b | 2026-09-04 | beta | Truth-synced PR #39 audit merge, PR #40 Android restoration with first physical A07 render, mobile login rewrite (working tree), machine move + full local toolchain, issue #41, and the Supabase pause gate. | `7b37a6e` | Claude |
| 0.2.17b | 2026-08-31 | beta | Bumped GenesisBlockDB to main `79b41a3` (0.2.5) with `retention: None` on every `OpenOptions` and delta-based frontier assertions; Rust 419/419, frontend build and Node suites green. | working-tree | Claude |
| 0.2.16b | 2026-08-31 | beta | Closed the 1000-row read ceiling via GenesisBlockDB offset paging (`1ff6862`) and whole-read `query_all` across all length-driven readers; summarise/export/delegate/backup now cover recordings past 1000 rows. | `db0b779` | Claude |
| 0.2.15b | 2026-08-26 | beta | Truth-synced merged Google Drive/Native Broker local evidence, current focused tests, baseline warnings, and the Docker-bounded W1 verification gap. | `888aded` | ATHER |
| 0.2.14b | 2026-08-23 | beta | Added the approved local Google Drive native PKCE/keyring, metadata audit, separate UI, resumable appDataFolder transport, and digest-bound restore; external provider/deployment/device gates remain open. | working-tree | ATHER |
| 0.2.13b | 2026-08-23 | beta | Staged the pinned faster-whisper small model and 11-file CUDA 12/cuDNN 9 bundle; standalone GPU smoke passed, while Live Meeting/device/connector UAT remains open. | working-tree | ATHER |
| 0.2.12b | 2026-08-23 | beta | Truth-synced the merged PR #16 state and separated staged package, model, and CUDA-runtime evidence; physical, restore, connector, and release gates remain open. | working-tree | ATHER |
| 0.2.11b | 2026-08-19 | beta | PR #16 pushed and green but unmerged; routing, backup-payload and connector-timeout defects closed at source with 238/238 Rust and 46/46 Node evidence; device and restore gates unchanged. | `68f0201` | ATHER |
| 0.2.10b | 2026-08-19 | beta | Phase 4 Tasks 5–9 landed on `codex/phase-4-filesystem-test-backup`; automated backup/restore and reconciliation evidence recorded, release/U9 gates unchanged. | working-tree | ATHER |
| 0.2.9b | 2026-08-14 | beta | Current desktop/web build and 212-test Rust evidence recorded; missing Whisper runtime and two high npm audit findings prevent a live-transcription/release claim. | working-tree | ATHER |
| 0.2.8b | 2026-08-14 | beta | Published and verified the public Desktop v0.1.0 channel; production Landing cutover remains the final gate. | pending | ATHER |
| 0.2.7b | 2026-08-14 | beta | Verified the Windows CPU release candidate, real-device Live Meeting transcript, installer runtime, and production-style web CTA before publication. | pending | ATHER |
| 0.2.6b | 2026-08-12 | beta | Phase 3 follow-up merged to `main`; post-merge frontend/Rust CI passed while provider/device and release gates remain open. | `cea2d93` | ATHER |
| 0.2.5b | 2026-08-12 | beta | Closed the prior full Rust regression, expanded annotation intent, and recorded bounded restart smoke plus environment-bounded UAT blockers. | pending | ATHER |
| 0.2.4b | 2026-08-11 | beta | Added verified Sprint 4 operator workflow and remaining UAT boundaries. | pending | ATHER |
| 0.2.3b | 2026-08-11 | beta | Added verified Sprint 3 bounded stdio backend evidence and remaining UI/UAT gaps. | pending | ATHER |
| 0.2.2b | 2026-08-11 | beta | Added verified Sprint 2 external-retrieval trust-foundation evidence and remaining runtime/UI gaps. | pending | ATHER |
| 0.2.1b | 2026-08-11 | beta | Added verified Live Meeting rail entry and Sprint 1 external MCP contract/schema evidence. | pending | ATHER |
| 0.2.0b | 2026-08-11 | beta | Recorded routed Live Meeting capability, verification boundaries, entry mismatch, and external retrieval gap. | pending | ATHER |
| 0.1.3b | 2026-07-19 | beta | Recorded release-layout GPU smoke evidence. | N/A | ATHER |
| 0.1.2b | 2026-07-19 | beta | Recorded the clean-path GPU transcription smoke result. | N/A | ATHER |
| 0.1.1b | 2026-07-19 | beta | Recorded standalone GPU runtime implementation and validation evidence. | N/A | ATHER |
| 0.1.0b | 2026-07-05 | beta | Added real progress doc. | N/A | ATHER |
