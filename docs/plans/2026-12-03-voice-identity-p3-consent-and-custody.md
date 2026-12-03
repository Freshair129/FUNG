---
version: "0.1.8b"
created_at: "2026-12-03"
last_update: "2026-12-03"
status: "beta"
superseded_by: null
attributes:
  domain: "speaker-identity"
  doc_type: "plan"
  scope: "P3 of the voice identity design, split into P3a (consent, custody, lifecycle, backup) and P3b (embedding worker, template commit, enrollment UI)"
  language: "Thai-first"
---

# Voice identity P3 — consent, เก็บเสียงแบบเข้ารหัส และการลบ

แผนนี้ทำ P3 ของ [domain design v0.3.0b §15](../specs/2026-09-21-speaker-identity-domain-design.md#15-ลำดับพัฒนาและ-dependency-gates)
ตาม [P0 contract](../../contracts/voice-identity-v1.yaml) บน branch `feature/voice-identity-p3` ซึ่งแตกจาก `feature/voice-identity-p2` (commit 115ccb3, PR #151)

## 1. Authority และ gates

- Owner ตอบ "all of it" ต่อคำถามเริ่ม P3 (ส่งผ่าน lead session 2026-12-03)
- Gate ที่ยังไม่ผ่าน:
  1. **ข้อความ consent ในแอป** ต้องอนุมัติก่อน P3 ship (`authority.consent_wording`) → ร่างอยู่ที่ [voice-identity-in-app-consent-wording.md](../ai-system/voice-identity-in-app-consent-wording.md)
  2. **โมเดลที่เลือกจาก P2** ยังไม่มี (ยังไม่ได้วัด) → การสร้าง template ต้องรอ
- จึงแบ่ง P3 เป็นสองส่วน และ feature flag `voice_identity` ปิดเป็นค่าเริ่มต้นตลอด

## 2. P3a — ทำได้ตอนนี้ (ไม่ต้องใช้โมเดล ไม่มี UI)

| Task | ขอบเขต | Contract |
| --- | --- | --- |
| T1 schema_v20 | 4 ตาราง + 3 indexes แบบ add-only; install ซ้ำได้ | `schema` |
| T2 voice_biometric keys | `validate_voice_key_ref`, key backend (create/load/delete), แยกจาก `people_metadata`; template key ต่อ revision, sample key ต่อ sample | `custody.key_namespace` |
| T3 shredding + reconciler | destroy_pending → delete key → ลบ `.enc` → destroyed; reconciler ตอน startup; error `VOICE_KEY_DESTROY_FAILED`; ทำงานแม้ flag ปิด | `custody.shredding`, `lifecycle.flag_off` |
| T4 voice path guard | โมดูล path ใหม่ใช้ `scoped_fs` reparse check + handle-relative open; non-Windows → feature ปิด | `custody.paths` |
| T5 consent service | grant (voice.enroll / match / reuse, scope project/recording) เป็น revision ใหม่ที่แก้ไม่ได้; expiry คำนวณตอนอ่าน; ผูก `subject_profile_lineage_id` | `voice_consents` |
| T6 enrollment session | start (ต้องมี voice.enroll consent ที่ active, จอง lineage), add dedicated_capture sample (PCM เข้ารหัสด้วย key ต่อ sample ตาม write protocol), quality check เบื้องต้น (ความยาว/เงียบ/clip), cancel แล้วทำลาย sample | `voice_enrollment_sessions`, `voice_identity_samples` |
| T7 revoke / suspend / delete | revoke ทั้ง lineage: ยกเลิก session/job, ทำลาย sample/template, voice_match pending → revoked, ชื่อที่ยืนยันเองคงอยู่; delete preview/commit | `lifecycle` |
| T8 job kind | `VoiceIdentityEnroll` ไม่ต้องมี recording, input ref `enrollment:<id>`; job แถวเก่า 5 ชนิด parse เหมือนเดิม; ยังไม่มี worker → job ล้มด้วย `MODEL_NOT_SELECTED` | `jobs` |
| T9 backup / restore | export ไม่รวม voice assets/keys (นับ `excluded_voice_assets`); restore: custody voice → destroyed, profile → suspended(needs_reenrollment) ยกเว้น revoked/destroyed, consent → restored_suspended, match_enabled → false, ไม่ใช้ key เก่าซ้ำ | `backup` |
| T10 commands | `voice_identity_status`, `enrollment_start/add_sample/cancel`, `suspend`, `revoke`, `delete_preview/commit` ผ่าน `NativeOwnerUnlockSession`; flag ปิด → ปฏิเสธทุกอย่างยกเว้น status/revoke/delete | `commands` |

Required tests ใน P3a (จาก `required_tests.p3`): schema_v20_install_idempotent, legacy_job_rows_parse_unchanged, enroll_job_without_recording, consent_required_before_enroll, consent_bound_to_lineage, enrollment_cancel_cleanup, sample_delete_shreds_its_key, key_shredded_on_revoke, destroy_pending_reconciled_at_startup, reparse_point_rejected, backup_excludes_voice_assets, restore_tolerates_dangling_voice_custody, restore_forces_reenrollment, restore_never_unrevokes, restore_suspends_consents_and_roster, same_host_restore_does_not_reuse_voice_keys

## 2a. P3a — what was built (0.1.7b)

Status: **IMPLEMENTED (PR #156).** Seven independent agent review rounds (not human approval) were done; 0.1.2b to 0.1.7b fix their findings, and the seventh round found the change merge-ready. Evidence is the Rust unit tests listed below; nothing here proves runtime behaviour in the desktop app.

| Task | Where | Notes |
| --- | --- | --- |
| T1 | `genesis_adapter::schema_v20()` | Four tables, the three contract indexes, plus two unique indexes for the contract `unique` keys (`voice_consents(consent_id, consent_revision)`, `voice_identity_profiles(lineage_id, profile_revision)`). `install()` now registers `schema_v19()` explicitly and `schema()` is v20. |
| T2 | `meeting_intelligence_schema.rs` | `validate_voice_key_ref`, `voice_sample_key_ref`, `voice_template_key_ref`, `VoiceKeyBackend` (create / get / delete), `OsVoiceBiometricKeyBackend` (keyring service `FUNG`, account `voice_biometric::<...>`), test double `InMemoryVoiceKeyBackend`. `create_key` never reuses an existing entry (`VOICE_KEY_REF_COLLISION`). `validate_key_ref` (people) is unchanged. |
| T3 | `voice_identity::shred_custody`, `reconcile_at_startup`, `expire_stale_sessions` | Shredding works on the custody row: delete key, delete file, then `destroyed` (with the owning sample or profile revision) in one commit. Failure leaves `destroy_pending` and surfaces `VOICE_KEY_DESTROY_FAILED`. The reconciler runs in `lib.rs` setup for every launch, flag on or off; it also closes open sessions that expired or lost their consent (shredding their clips), and removes `.enc` files with no pending/active custody row. Enrollment start runs the same session expiry for the owner's vault. |
| T4 | `voice_identity::VoiceDir` | Pins the ancestors with `scoped_fs::pin_ancestors`, opens `meeting-assets` and `voice` with `open_relative` (reparse refused, identity checked), creates files handle-relative. Non-Windows returns `VOICE_PATH_GUARD_UNAVAILABLE` and the flag cannot turn on. |
| T5 | `voice_identity::grant_consent_inner` | Immutable revisions; expiry derived at read time; `voice.enroll` must be project-scoped; the consent is bound to the lineage as its next revision when enrollment starts. Grant is a service function only (see limitations). |
| T6 | `start_enrollment_inner`, `add_sample_inner`, `close_enrollment_inner`, `check_sample_quality` | Write protocol: pending custody row, fresh per-sample key, sealed temp file, atomic rename, one compare-and-set commit for custody + sample + session. Quality thresholds: 3–30 s, RMS at least -45 dBFS, at most 0.1 % samples at magnitude 32700 or more. A failed clip is reported and nothing is stored. |
| T7 | `revoke_inner`, `suspend_inner`, `delete_preview_inner`, `delete_commit_inner`, `revoke_person_voice` | Lineage revoke follows `lifecycle.revoke`. Revoking a `voice.enroll` consent revokes the lineage; revoking a `voice.match` / `voice.reuse` consent revokes only that consent. Deleting one sample shreds that sample and every live template revision of the lineage (each still holds its embedding): older revisions end `destroyed`, the newest stays as the lineage's `suspended(needs_reenrollment)` record with its template shredded. Archiving a People profile first validates the archive request, then revokes every voice lineage of that person, and reports a pending shred as `VOICE_KEY_DESTROY_FAILED` before archiving (`meeting_people_profile_archive`). Consent subjects are read first and nothing changes until all are classified. A missing people key fails closed with `VOICE_KEY_UNAVAILABLE`; any other keystore error with `VOICE_REVOKE_FAILED` (retryable). Only a structurally malformed envelope or payload is corruption. Any failed authentication or AAD check on any consent fails closed with `VOICE_REVOKE_SUSPECTED_KEY_PROBLEM` before any write: every key a vault ever has shares one key ref, so a tampered row cannot be told apart from a wrong key. A damaged consent in a lineage is attributed through any other consent of that lineage that still opens, so a damaged sibling never condemns a healthy lineage. A lineage is revoked without attribution only when no consent in it can be read and it still holds live data (sessions, samples, templates, custody or voice_match links): such data can never pass the consent gate again. An unbound damaged live consent is simply revoked. If more than one over-revoke target of any kind (a lineage or an unbound consent) turns up in one call, the command fails closed with `VOICE_REVOKE_SUSPECTED_KEY_PROBLEM`. The archive command returns `{ voiceConsentsRevoked, voiceSamplesDestroyed, undecryptableConsentsRevoked }` and logs the count (no ids). If the archive commit fails after the revoke, the error says the voice data was already revoked and a retry finishes the archive. Revoke, delete, cancel and suspend retry read + commit up to 5 times (50/100/200/400 ms backoff) when an unrelated commit moves the ledger frontier. |
| T8 | `job_engine.rs` | `JobKind::VoiceIdentityEnroll` (`voice.identity.enroll`), `requires_recording() == false`, input ref `enrollment:<id>` in slot 0, `JobRow.enrollment_id`; `first_input_ref` never returns an enrollment ref; runs fail with `MODEL_NOT_SELECTED`. `JobKind::ALL` (user-runnable) is unchanged; the new kind is in `JobKind::STORED` and `recovery` uses `parse_stored`. |
| T9 | `export_private_meeting_assets_for_backup_counted`, `validate_restored_private_meeting_assets`, `voice_identity::apply_restore_rules`, `backup.rs` | Voice rows are filtered before the owner check and the empty early return; `PrivateMeetingAssetsBackupSummary.excluded_voice_assets` counts them. Restore runs the rules on every restored ledger before verification (pre-v11 and pre-v20 ledgers are tolerated), then reconciles the restored ledger with the live ledger's pending/active voice keys protected. |
| T10 | `lib.rs` | Eight commands, all through `genesis_adapter::with_native_owner_context` (actor and vault from the session, `LOCAL_OWNER_LOCKED` when locked); request structs use `deny_unknown_fields`; DTOs carry no vectors, keys or paths. |

### Feature flag

`AppState.voice_identity_enabled`, read once at startup from `FUNG_VOICE_IDENTITY=1` (same pattern as `FUNG_TASK_DISPATCH`), forced off on non-Windows. Off refuses `voice_identity_enrollment_start`, `_add_sample` and `voice_identity_suspend` with `VOICE_IDENTITY_DISABLED`. `voice_identity_status`, `voice_identity_enrollment_cancel` (it destroys data), `voice_identity_revoke`, `voice_identity_delete_preview` and `voice_identity_delete_commit` always run.

### Decisions made in P3a

- Consent subject, actor, enrollment person and sample source refs are IdentityEnvelopes under the vault `people_metadata` key (metadata, not biometrics), AAD model context `voice_metadata::<kind>`. The consent subject is sealed once at revision 1 and copied to later revisions.
- Sample PCM AAD: scope `voice_sample`, entity = sample id, revision = sample revision, model context `voice_biometric::capture@1::pcm16le_16k_mono`. Samples are model-independent so they can be re-embedded after a model change (OD-02).
- Voice `.enc` files use a small binary frame (`FVI1`, header length, IdentityEnvelope v1 fields as JSON, raw ciphertext) instead of a JSON byte array.
- A `voice_match` link names its lineage in `evidence_ciphertext_ref` as `voice-match:<lineage-hex>:<digest>`, so revoke finds a lineage's links without decrypting. **P4 must write this format.**
- Revoke: pending `voice_match` links become `revoked` (revision + 1, person ref and evidence cleared). Confirmed `voice_match` links keep the same revision and sealed name; only `evidence_ciphertext_ref/sha256` are cleared. Manual links are never touched.
- Restore: voice custody rows become `destroyed` tombstones with `retention_json.key_shredded = false`; the reconciler then deletes any same-host keyring entry. Live samples become `destroyed`; profiles in `destroy_pending` become `destroyed`; other non-terminal profiles become `suspended(needs_reenrollment)`; open enrollment sessions are cancelled; every consent gets `restored_suspended = true`; every `recording_participants.match_enabled` becomes `false`.

### Tests (Rust, grep these names)

Required P3a tests: `schema_v20_install_idempotent`, `legacy_job_rows_parse_unchanged`, `enroll_job_without_recording`, `consent_required_before_enroll`, `consent_bound_to_lineage`, `enrollment_cancel_cleanup`, `sample_delete_shreds_its_key`, `key_shredded_on_revoke`, `destroy_pending_reconciled_at_startup`, `reparse_point_rejected` (Windows only), `backup_excludes_voice_assets`, `restore_tolerates_dangling_voice_custody`, `restore_forces_reenrollment`, `restore_never_unrevokes`, `restore_suspends_consents_and_roster`, `same_host_restore_does_not_reuse_voice_keys`.

Extra: `feature_flag_defaults_off_and_refuses_with_a_clear_code`, `voice_key_refs_are_validated_apart_from_people_keys`, `sample_quality_checks_duration_silence_and_clipping`, `voice_rows_hold_no_plaintext_person_or_audio`, `revoke_survives_an_unrelated_interleaved_commit`, `expired_and_unconsented_sessions_are_shredded`, `revoking_a_match_consent_revokes_only_that_consent`, `archiving_a_person_revokes_their_voice_lineages`, `restore_rules_tolerate_a_pre_v11_ledger`, `orphan_enc_files_are_swept_at_startup`, `post_restore_reconcile_protects_live_keys`, `revoked_corrupt_consent_does_not_block_a_later_archive`, `key_unavailable_during_archive_fails_closed`, `damaged_sibling_consent_never_condemns_a_healthy_lineage`, `lineage_with_no_readable_consent_is_revoked_and_counted`, `two_unattributable_lineages_fail_closed`, `wrong_key_with_one_foreign_lineage_fails_closed`, `wrong_key_with_only_unbound_consents_fails_closed`, `tampered_consent_fails_closed_even_when_another_consent_opens`, `fresh_key_under_the_same_ref_fails_closed`, `live_corrupt_consent_is_revoked_and_the_archive_proceeds`, `one_unclosable_session_does_not_stop_the_expiry_sweep`. `reparse_point_rejected` covers a junction at `meeting-assets/voice`, at `meeting-assets`, and at the sample file itself.

The voice tests live in `src-tauri/src/voice_identity_tests.rs` (`voice_identity::tests`) and reuse the People fixture, which `genesis_adapter::tests` now exposes as `pub(crate)`; the two job tests are in `job_engine.rs`.

### Known limitations

- No consent-grant Tauri command. The contract's v1 command list has none and the consent wording is not approved, so `grant_consent_inner` is reachable only from native code and tests. Until P3b adds the wizard, `voice_identity_enrollment_start` cannot succeed in the app.
- No enrollment commit, embedding worker or template creation (P3b). `enqueue_voice_enrollment` has no production caller yet. Profiles are only created by tests.
- **Restore adoption gap.** Restore writes a separate `restore-<archive>` ledger; adopting it happens outside the app, so there is no code point to shred the current ledger's voice custody "before adoption". The post-restore reconcile shreds restored tombstones except keys the live ledger still uses (pending/active custody). After the user switches to the restored ledger, its startup reconcile shreds the protected keys, but voice keys and `.enc` files the old ledger created *after* the backup point are unknown to the restored ledger and stay orphaned in the shared keyring and the old data root. Closing this needs an explicit "adopt restored ledger" step that revokes the old ledger's voice data first.
- **Sample delete always suspends.** The contract says rebuild the template from the remaining samples or suspend if too few remain; without the P3b worker P3a can never rebuild, so every sample delete suspends the lineage as `needs_reenrollment`. This is the safe side of the contract rule; P3b adds the rebuild branch.
- **Known dead end, vault-wide: no person can be archived in P3a while any voice consent in the vault fails to authenticate.** If the vault's people_metadata key is missing (`VOICE_KEY_UNAVAILABLE`), or any consent of anyone fails authentication (`VOICE_REVOKE_SUSPECTED_KEY_PROBLEM`: a different key under the same ref, for example after a restore on a new machine, or a tampered or bit-rotted row), archiving every person is blocked and nothing changes. Restoring the original keyring entry from the original machine or a backup fixes the key cases; it does not fix a bit-rotted row. An owner-confirmed override is planned for P3b or P4.
- **Accepted risk: a structurally malformed consent can be over-revoked.** Someone with write access to the ledger can make a victim's only consent unparseable, and the next archive of any person then shreds that victim's live lineage (at most one target per call). Requiring owner confirmation for over-revokes is planned with the override.
- **Not surfaced yet:** `MeetingPeoplePanel` ignores the archive result, so `undecryptableConsentsRevoked` is logged but not shown. Each over-revoked lineage commits separately, so a mid-loop failure leaves a partial revoke; that is the safe direction and a retry completes it.
- **Follow-up done (0.1.8b):** People profile creation no longer mints a fresh key under an existing vault ref. `ensure_people_metadata_key` mints only when no row in the vault references the key and otherwise fails with `PEOPLE_KEY_UNAVAILABLE`. See [People key: no silent re-mint](2026-12-03-people-key-no-silent-remint.md).
- `sessions_failed` and `refused_entries` are counts without per-item reason codes. `expire_error` holds a stable code only (`VOICE_SESSION_EXPIRY_FAILED` for any non-code text).
- The startup reconciler records a session-expiry failure (`expire_error`), per-session close failures (`sessions_failed`) and refused or unreadable directory entries (`refused_entries`) in its report, keeps shredding, and logs the whole report (counts and codes only).
- `apply_restore_rules` commits its row rewrites in chunks of 500. A failure part-way leaves the restore target partly rewritten; the restore then fails and the target is removed by the existing restore cleanup, but the rules are not one atomic transaction.
- The conflict backoff (at most 750 ms of sleep) runs while the command holds the `meeting_owner_session` mutex. The post-restore reconcile runs only when the live ledger is known; otherwise the restored ledger's own startup reconcile does it.
- `backup_excludes_voice_assets` proves the export with no owner session and a mixed ledger, and restore validation of a mixed ledger; an export with a real owner session is not tested because it reads the real OS keyring.
- Restore rules are tested on two real Genesis backup/restore round trips (`restore_tolerates_dangling_voice_custody`, `post_restore_reconcile_protects_live_keys`); the other restore tests apply the rules to a live fixture ledger. The full `backup::restore` path with a voice ledger is covered only by the existing backup tests running through the new hook.
- No Genesis-side `jobs.type` vocabulary check exists (Genesis stores `type` as free text). The only CHECK is the legacy SQLite DDL in `lib.rs`, which already lacks the engine kinds (`transcript.retry`, `speakers.diarize`); it was left unchanged.
- The base64 PCM arrives through Tauri IPC as a `String`; the request struct zeroizes it on drop, but the IPC layer's own buffers are outside FUNG's control.
- `TS` types were not changed: `backupFlow.ts` does not yet read `excludedVoiceAssets`, and there is no voice UI.
- The plaintext `source_kind`, `quality_json.duration_ms` and `compatibility_key` columns are treated as non-identifying sample metadata.

## 3. P3b — รอ gate

- `scripts/speaker_embedding.py` worker + isolation (scrubbed env, job object) และ test `worker_has_no_db_or_key_access`
- enrollment commit: embedding → template revision ที่แก้ไม่ได้ (`template_immutable_revision`)
- `enrollment_crash_in_embedding_state`, `sample_quality_rejects_overlap`
- Enrollment wizard UI ด้วยข้อความ consent ที่ owner อนุมัติแล้ว
- เริ่มได้เมื่อ: P2 เลือกโมเดลแล้ว **และ** owner อนุมัติข้อความ consent

## 4. ไม่ทำใน P3

Matching (`speakers.identify`), review UI, gallery — เป็น P4

## Version Diff

| Version | Change |
| --- | --- |
| 0.1.0b | First P3 plan with the P3a/P3b split. |
| 0.1.1b | P3a implemented in the working tree: what was built, decisions, test names and known limitations. |
| 0.1.8b | ensure_key follow-up marked done: profile creation refuses to mint over sealed rows (`PEOPLE_KEY_UNAVAILABLE`). |
| 0.1.7b | Sixth-review fix: any authentication/AAD failure fails closed (no key-ref heuristic); only malformed rows are corrupt; one Thai key-recovery message; archive dead end and ensure_key follow-up documented. |
| 0.1.6b | Fifth-review fix: authentication failures count as corruption only when another consent under the same key ref opens; unbound damaged consents share the one-target safety valve; `VOICE_KEY_UNAVAILABLE` with Thai messages; key recovery documented. |
| 0.1.5b | Fourth-review fix: damaged-consent handling classifies key failures (fail closed) apart from corruption, attributes lineages through readable sibling consents, over-revokes only unattributable live lineages with a one-lineage safety valve, and returns the count from the archive command. |
| 0.1.4b | Third-review fixes: damaged consents fail toward revoking instead of blocking archives, per-session expiry failures counted, archive-after-revoke error message, full reconcile log, sweep read errors counted, limitations for backoff and restore chunking. |
| 0.1.3b | Re-review fixes: fail-closed person revoke, archive validated before revoke, retry backoff, reconciler keeps going on expiry/sweep errors, no post-restore shred without the live ledger, clippy clean. |
| 0.1.2b | Review fixes: conflict retry, session expiry sweep, template shredding on sample delete, pre-v11 restore guard, post-restore reconcile, consent-only revoke for match/reuse, cancel with flag off, person archive revokes voice, orphan `.enc` sweep, stronger tests. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0b | 2026-12-03 | beta | P3 split into model-independent P3a and gated P3b. | working-tree | CLAUDE |
| 0.1.1b | 2026-12-03 | beta | P3a (T1–T10) implemented and recorded; P3b unchanged. | working-tree | CLAUDE |
| 0.1.2b | 2026-12-03 | beta | Independent agent review findings fixed; restore adoption gap recorded. | working-tree | CLAUDE |
| 0.1.3b | 2026-12-03 | beta | Re-review findings and clippy fixed. | working-tree | CLAUDE |
| 0.1.4b | 2026-12-03 | beta | Third-review findings fixed on top of 4f26d78. | working-tree | CLAUDE |
| 0.1.5b | 2026-12-03 | beta | Fourth-review blocker and findings fixed. | working-tree | CLAUDE |
| 0.1.6b | 2026-12-03 | beta | Fifth-review wrong-key classification fixed. | working-tree | CLAUDE |
| 0.1.7b | 2026-12-03 | beta | Sixth-review blocker fixed with the fail-closed rule. | working-tree | CLAUDE |
| 0.1.8b | 2026-12-03 | beta | People key re-mint follow-up closed on `fix/people-key-no-silent-remint`. | working-tree | CLAUDE |
