---
version: "0.1.5m"
created_at: "2026-10-19"
last_update: "2026-12-26"
status: "beta"
superseded_by: null
attributes:
  domain: "project-planning"
  doc_type: "documentation-index"
  scope: "FUNG implementation plans"
  language: "Thai-first"
---

# FUNG implementation plans

แผนในโฟลเดอร์นี้ระบุขอบเขตและลำดับงาน ไม่ใช่หลักฐานว่างานเสร็จหรือฟีเจอร์ทำงานแล้ว

## จุดอ้างอิงหลัก

- [Root error boundary](2026-12-26-error-boundary.md) — candidate; a recovery screen instead of an empty window (ENG-08). Unit-tested; seen in the running app, opening the log folder and copy not verified.
- [Log to disk and export diagnostics](2026-12-26-diagnostic-logs.md) — candidate; redacted rotating log and a user-saved diagnostics zip (ENG-07). Unit-tested; export also run once in the app.
- [Capture safety](2026-12-26-capture-safety.md) — candidate; block sleep while recording, ask before closing, one disk-space guard for every audio writer, and no 512 MiB cap on audio export (CAP-01 to CAP-04). Unit-tested; the sleep block and close dialog were also checked in the running app.
- [fung-cli read-only commands](2026-12-03-fung-cli-read-commands.md) — beta; `project list`, `transcript show`, `job list`, `summary list` over four new token-gated, loopback-only contract read routes; no write commands, GAP-11 scope still open.
- [Product MCP MCP-05 — project, recording and transcript reads](2026-12-03-product-mcp-05-read-tools.md) — draft; `fung.project.list`, `fung.recording.list` and `fung.transcript.get` with grant-scoped bounded reads, sealed cursors and anonymous speaker labels. Summary/export lists deferred; MCP-05 stays IN_PROGRESS.
- [Transcript export — TXT and JSON](2026-12-03-transcript-text-json-export.md) — beta; `export.render` also writes `transcript-<id>.txt/.json` (and `-named` only for opted-in unlocked runs) from the same cues as SRT/VTT.
- [Voice identity P1 — roster and resolver](2026-12-01-voice-identity-p1-roster-and-resolver.md) — beta; meeting roster on `recording_participants` and confirmed names only in user-initiated export/summary while unlocked.
- [Voice identity P2 — qualification harness](2026-12-01-voice-identity-p2-qualification-harness.md) — beta; offline WeSpeaker/ECAPA scoring harness and corpus rules; real runs wait on the owner's consented corpus.
- [People key: no silent re-mint](2026-12-03-people-key-no-silent-remint.md) — beta; profile creation mints the vault People key only when no sealed row references it, otherwise `PEOPLE_KEY_UNAVAILABLE`.
- [Voice identity P3 — consent and custody](2026-12-03-voice-identity-p3-consent-and-custody.md) — beta; P3a consent records, encrypted samples, shredding, revoke/delete and backup/restore rules behind a default-off flag; P3b waits on model selection and approved consent text.
- [Endpoint-first release plan](2026-11-07-endpoint-first-release-plan.md) — candidate; delivers endpoint capture as the release per-app mode (UI, transcription, installed acceptance), creates a project on first routed start when needed, and marks PID experimental per the [2026-11-07 decision](../decisions/2026-11-07-endpoint-first-release-pid-experimental.md).

- [Backlog closure and gap plan](2026-11-07-backlog-closure-and-gap-plan.md) — candidate; secures the uncommitted #96 branch work, closes evidenced issues, and lists Boss stop points. Not completion evidence.

- [Incident/RCA documentation](2026-11-01-incident-rca-documentation.md) — approved documentation structure, templates and #96 records; no audio acceptance change.

- [PID upstream boundary investigation](2026-11-01-pid-upstream-boundary.md) — candidate; raw epoch/onset/cadence analysis, TDH admission and release-boundary study. Four actual PCM16/Float32 comparisons also fail; no product repair or installed acceptance inferred.

- [PID root attribution diagnostic](2026-11-01-pid-root-attribution.md) — candidate; compare owned silent-parent and rendering-child capture roots before further product changes. Both installed release gates remain required.

- [Routed-source export](2026-11-01-routed-source-export.md) — candidate; installed typed source/epoch WAV correspondence and repeat reuse verified; broader acceptance remains open.
- [Routed recovery](2026-11-01-routed-recovery.md) — candidate; installed six-second committed-prefix recovery verified across two reopen runs; no power-loss or uncommitted-tail claim.
- [Routed writer buffering](2026-11-01-routed-writer-buffering.md) — candidate; bounded 250 ms coalescing, write-stage measurements and sustained installed capture gate.

- [Playback close ownership](2026-10-30-playback-close-ownership.md) — `candidate`; retained cleanup owner and fail-closed close lifecycle, with CPU-only verification before hardware acceptance.

- [Completed routed-source playback](2026-10-29-completed-source-playback.md) — `candidate`; bounded source access, reviewed selection and quarantine cancellation remain prerequisites for installed endpoint playback.

- [PID Stop versus renderer destruction](2026-10-29-pid-stop-versus-destruction.md) — `candidate`; owned fixture study, not yet evidence of an arbitrary-application repair or installed acceptance.

- [PID engine-period admission](2026-10-29-pid-engine-period-admission.md) — readonly two-HDMI capability gate; actual minimum=default480frames blocks the conditional smaller-period audio study. No repair/package acceptance.

- [Direct acquisition experiment and recovery guard](2026-10-29-direct-acquisition-and-recovery-guard.md) tests the remaining size-hint admission hypothesis and fences legacy recovery from routed sources. Native failure does not unlock production adoption or package acceptance.

- [PID original-buffer diagnostic](2026-10-28-pid-original-buffer-diagnostic.md) extends the test-only pre-clock evidence to original stereo before decode; it does not implement a production PID repair or close either installed gate.

- [Dedicated endpoint routing](2026-10-25-dedicated-endpoint-routing-plan.md) owns the capture-routing implementation sequence; the [native session lifecycle subplan](2026-10-27-native-capture-session-lifecycle-plan.md) is an unimplemented Task 2 candidate after n03 attribution.

- [Application renderer-transition repair, issue 96](2026-10-25-issue-96-application-transition.md) tracks root-cause isolation, source regressions and installed-package release gates.

- [Multichannel source-export repair, issue 97](2026-10-24-multichannel-source-export-fix.md) specifies all-channel custody, atomic media publication, timeline fail-closed behavior and honest job outcomes; acceptance evidence remains separate.

- [Product MCP feature roadmap](2026-10-20-product-mcp-feature-roadmap.md) เป็น roadmap ที่อยู่ระหว่าง execution; [execution DAG](2026-10-20-product-mcp-execution-dag.json) เป็น checkpoint ledger (ไม่ใช่ scheduler หรือหลักฐานว่า feature ทำงานแล้ว). MCP-00 inventory และ MCP-01 contract v0.1.4b ผ่าน independent review; MCP-02 loopback bridge อยู่ระหว่างตรวจรับ implementation.

- [Master implementation plan](2026-08-09-fung-master-implementation-plan.md) เป็นแผนระยะและ protocol ที่ระบุไว้ใน repo `AGENTS.md`; ตรวจสถานะจริงกับ Desktop/Mobile status docs ก่อนใช้.
- [Desktop current progress](../Desktop/08-real-progress.md) และ [Mobile implementation status](../Mobile/IMPLEMENTATION_STATUS.md) เป็นแหล่งดูผลการทำงานและ gate ล่าสุดตาม platform.
- [Desktop meeting workflow MVP implementation](2026-10-22-desktop-meeting-workflow-mvp.md) follows the approved Home → Live → Archive journey and tracks app/system source capture, measured per-channel waveforms, mockup evidence, and MVP verification gates.
- [Dated execution plans](.) เป็นเอกสารงานตามวันที่และ feature; สถานะของแต่ละแผนอยู่ใน front matter/เนื้อหาของไฟล์นั้น.
- [External retrieval plan](2026-08-11-live-meeting-external-retrieval-implementation.md) เป็นแผนที่ย้ายมาจาก path เก่า; compatibility pointer ยังอยู่ที่ `../implementation-plan.md`.

## กติกา

- ตั้งชื่อแผนใหม่เป็น `YYYY-MM-DD-<feature>-plan.md` หรือใช้รูปแบบที่ชัดเจนซึ่งมีอยู่ในชุดเดิม.
- ลิงก์ไปยัง requirement/spec ที่เป็นต้นทาง และระบุ decision/architecture dependency.
- ระบุ prerequisite, owner, task, verification evidence และ exit criteria.
- เมื่อแผนถูกแทนที่ ให้ระบุสถานะและลิงก์ใหม่; อย่าอัปเดตแผนเก่าให้ดูเหมือนผลทดสอบปัจจุบัน.

## Additional dated plans

- [2026-08-05-zoom-meeting-ingestion](2026-08-05-zoom-meeting-ingestion.md)
- [2026-08-08-auth-login-ui](2026-08-08-auth-login-ui.md)
- [2026-08-08-byom-tts-provider](2026-08-08-byom-tts-provider.md)
- [2026-08-09-phase-0-stabilize](2026-08-09-phase-0-stabilize.md)
- [2026-08-09-phase-1-pairing-login](2026-08-09-phase-1-pairing-login.md)
- [2026-08-09-phase-2-fungwire](2026-08-09-phase-2-fungwire.md)
- [2026-08-09-phase-3-byom-cloud-keys](2026-08-09-phase-3-byom-cloud-keys.md)
- [2026-08-13-phase-4-google-drive-backup-mobile-account](2026-08-13-phase-4-google-drive-backup-mobile-account.md) — `superseded`
- [2026-08-23-recording2-smart-gift-catalog-task-breakdown](2026-08-23-recording2-smart-gift-catalog-task-breakdown.md) — `candidate`
- [2026-09-17-callmd-playback-diagnostic-orchestration](2026-09-17-callmd-playback-diagnostic-orchestration.md) — `beta`
- [2026-09-17-callmd-playback-diagnostic-review](2026-09-17-callmd-playback-diagnostic-review.md) — `under review`
- [2026-09-17-callmd-playback-diagnostic-verification](2026-09-17-callmd-playback-diagnostic-verification.md) — `under review`
- [2026-09-17-callmd-playback-fixture-fix-orchestration](2026-09-17-callmd-playback-fixture-fix-orchestration.md) — `beta`
- [2026-09-17-callmd-playback-fixture-fix-review](2026-09-17-callmd-playback-fixture-fix-review.md) — `beta`
- [2026-09-17-callmd-playback-fixture-fix-verification](2026-09-17-callmd-playback-fixture-fix-verification.md) — `beta`
- [2026-09-17-callmd-pr59-ci-repair-orchestration](2026-09-17-callmd-pr59-ci-repair-orchestration.md) — `beta`
- [2026-09-17-callmd-pr59-ci-repair-review](2026-09-17-callmd-pr59-ci-repair-review.md) — `candidate`
- [2026-09-17-callmd-pr59-ci-repair-verification](2026-09-17-callmd-pr59-ci-repair-verification.md) — `beta`
- [2026-09-22-meeting-local-completion-remediation](2026-09-22-meeting-local-completion-remediation.md) — `candidate`
- [2026-09-22-phase-3-byom-acceptance-runbook](2026-09-22-phase-3-byom-acceptance-runbook.md) — `candidate`
- [2026-09-22-phase-3-controller-blocker-remediation](2026-09-22-phase-3-controller-blocker-remediation.md) — `beta`
- [2026-10-16-design-system-source-of-truth](2026-10-16-design-system-source-of-truth.md)
- [2026-10-20-product-mcp-feature-roadmap](2026-10-20-product-mcp-feature-roadmap.md) — active execution
- [2026-10-20-product-mcp-execution-dag](2026-10-20-product-mcp-execution-dag.json) — active checkpoint ledger, paired with the roadmap

- [Dedicated endpoint routing plan](2026-10-25-dedicated-endpoint-routing-plan.md) — `candidate`; native qualification gates product integration and installed acceptance.

- [PID packet lifecycle plan](2026-10-27-pid-packet-lifecycle-plan.md) — `beta`; offline component corrections and build-only candidate, with actual audio and both installed release gates deferred.
