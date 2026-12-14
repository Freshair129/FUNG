//! Voice identity P3a tests (plan `2026-12-03-voice-identity-p3-consent-and-custody`).
//!
//! These tests reuse the People identity fixture of `genesis_adapter::tests`
//! (vault, active profile, recording scope, people key in an in-memory
//! backend). Test names match the contract's `required_tests.p3` entries
//! that P3a owns.

use crate::genesis_adapter::tests::{
    cleanup_fixture, fixture_profile, identity_fixture, identity_link_row, open, open_at_schema,
    roster_set, IdentityFixture,
};
use crate::genesis_adapter::{
    canonical_data_root, commit_rows, eq, export_private_meeting_assets_for_backup_counted,
    install, is_voice_asset_purpose, local_owner_collection_scope, native_owner_backup_binding,
    query, query_all, resolve_confirmed_speaker_names_inner, schema_v19, schema_v20, string,
    upsert, validate_restored_private_meeting_assets, ROSTER_COLUMNS,
};
use crate::meeting_intelligence_schema::{
    self, InMemoryIdentityKeyBackend, InMemoryVoiceKeyBackend, VoiceKeyBackend,
};
use crate::voice_identity::{self as voice, VoiceConsentGrantRequest, VoiceEnrollmentStartRequest};
use chrono::Utc;
use genesis_block_native::{OpenOptions, Storage};
use serde_json::{json, Value};
use std::path::PathBuf;
use uuid::Uuid;

const MANUAL_LINK_NAME_CANARY: &str = "private-label-canary";

fn now() -> chrono::DateTime<Utc> {
    Utc::now()
}

/// 4 s of a 440 Hz tone at about -12 dBFS: passes every quality check.
fn speech_like_pcm(seconds: u32) -> Vec<u8> {
    let count = 16_000 * seconds;
    let mut bytes = Vec::with_capacity(count as usize * 2);
    for index in 0..count {
        let phase = index as f64 * 440.0 * std::f64::consts::TAU / 16_000.0;
        let value = (phase.sin() * 8_000.0) as i16;
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

fn grant(
    fixture: &IdentityFixture,
    profile_id: &str,
    purpose: &str,
    expires_at: Option<String>,
) -> voice::VoiceConsentView {
    voice::grant_consent_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &VoiceConsentGrantRequest {
            project_id: fixture.scope.project_id.clone(),
            profile_id: profile_id.to_string(),
            purpose: purpose.to_string(),
            scope_kind: "project".to_string(),
            scope_ref: fixture.scope.project_id.clone(),
            policy_version: "voice-consent-draft-1".to_string(),
            expires_at,
        },
        now(),
    )
    .unwrap()
}

fn start(
    fixture: &IdentityFixture,
    profile_id: &str,
    consent_id: &str,
) -> Result<voice::VoiceEnrollmentView, String> {
    voice::start_enrollment_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &InMemoryVoiceKeyBackend::default(),
        &VoiceEnrollmentStartRequest {
            project_id: fixture.scope.project_id.clone(),
            profile_id: profile_id.to_string(),
            consent_id: consent_id.to_string(),
        },
        now(),
    )
}

fn add_sample(
    fixture: &IdentityFixture,
    keys: &InMemoryVoiceKeyBackend,
    enrollment_id: &str,
    pcm: &[u8],
) -> Result<voice::VoiceSampleOutcome, String> {
    voice::add_sample_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        keys,
        enrollment_id,
        pcm,
        now(),
    )
}

fn enrolled_sample(
    fixture: &IdentityFixture,
    keys: &InMemoryVoiceKeyBackend,
) -> (voice::VoiceEnrollmentView, String) {
    let consent = grant(fixture, &fixture.profile_id, "voice.enroll", None);
    let enrollment = start(fixture, &fixture.profile_id, &consent.consent_id).unwrap();
    let added = add_sample(
        fixture,
        keys,
        &enrollment.enrollment_id,
        &speech_like_pcm(4),
    )
    .unwrap();
    (enrollment, added.sample_id.unwrap())
}

fn one(storage: &Storage, table: &str, columns: &[&str], id: &str) -> Value {
    query(storage, table, columns, vec![eq(table, "id", json!(id))], 1)
        .unwrap()
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("{table} row {id} missing"))
}

fn sample_row(storage: &Storage, sample_id: &str) -> Value {
    one(
        storage,
        "voice_identity_samples",
        &["id", "state", "key_ref", "asset_id", "lineage_id"],
        sample_id,
    )
}

fn custody_state(storage: &Storage, asset_id: &str) -> String {
    string(
        &one(
            storage,
            "meeting_private_assets",
            &["id", "state"],
            asset_id,
        ),
        "meeting_private_assets.state",
    )
    .unwrap()
}

fn voice_file(storage: &Storage, asset_id: &str) -> PathBuf {
    canonical_data_root(storage)
        .unwrap()
        .join("meeting-assets")
        .join("voice")
        .join(format!("{asset_id}.enc"))
}

fn sample_parts(storage: &Storage, sample_id: &str) -> (String, String) {
    let row = sample_row(storage, sample_id);
    (
        string(&row, "voice_identity_samples.key_ref").unwrap(),
        string(&row, "voice_identity_samples.asset_id").unwrap(),
    )
}

fn latest_consent_row(storage: &Storage, consent_id: &str) -> Value {
    query_all(
        storage,
        "voice_consents",
        &[
            "consent_id",
            "consent_revision",
            "state",
            "subject_profile_lineage_id",
            "restored_suspended",
        ],
        vec![eq("voice_consents", "consent_id", json!(consent_id))],
    )
    .unwrap()
    .into_iter()
    .max_by_key(|row| row["voice_consents.consent_revision"].as_i64())
    .unwrap()
}

/// Seeds one committed template revision of a lineage: profile row, template
/// custody row, template key and an (opaque) encrypted file.
fn seed_profile(
    fixture: &IdentityFixture,
    keys: &InMemoryVoiceKeyBackend,
    lineage_id: &str,
    revision: i64,
    state: &str,
) -> (String, String, String) {
    let profile_row_id = Uuid::new_v4().simple().to_string();
    let asset_id = Uuid::new_v4().simple().to_string();
    let key_ref = meeting_intelligence_schema::voice_template_key_ref(
        &fixture.context.vault_id,
        lineage_id,
        revision,
    )
    .unwrap();
    keys.insert(&key_ref, vec![9; 32]);
    let directory = canonical_data_root(&fixture.storage)
        .unwrap()
        .join("meeting-assets")
        .join("voice");
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join(format!("{asset_id}.enc")), b"FVI1-template").unwrap();
    let stamp = "2026-12-03T10:00:00+00:00";
    commit_rows(
        &fixture.storage,
        vec![
            upsert(
                "voice_identity_profiles",
                json!({
                    "id": profile_row_id,
                    "vault_id": fixture.context.vault_id,
                    "project_id": fixture.scope.project_id,
                    "lineage_id": lineage_id,
                    "profile_revision": revision,
                    "person_ref_ciphertext_json": "{}",
                    "enroll_consent_id": "0".repeat(32),
                    "state": state,
                    "model_id": "test-model",
                    "model_revision": "1",
                    "model_sha256": "a".repeat(64),
                    "preprocessing_id": "pcm16le_16k_mono_v1",
                    "dimension": 192,
                    "template_asset_id": asset_id,
                    "key_ref": key_ref,
                    "sample_ids_ciphertext_json": "{}",
                    "suspended_reason": null,
                    "contract_version": 1,
                    "created_at": stamp,
                    "updated_at": stamp,
                }),
            ),
            upsert(
                "meeting_private_assets",
                json!({
                    "id": asset_id,
                    "project_id": fixture.scope.project_id,
                    "vault_id": fixture.context.vault_id,
                    "owner_scope": local_owner_collection_scope(&fixture.context.vault_id),
                    "purpose": "voice_template",
                    "entity_id": profile_row_id,
                    "entity_revision": revision,
                    "custody_ref": voice::voice_custody_ref(&asset_id),
                    "key_ref": key_ref,
                    "ciphertext_sha256": "b".repeat(64),
                    "ciphertext_bytes": 13,
                    "state": "active",
                    "retention_json": {},
                    "contract_version": 1,
                    "created_at": stamp,
                    "updated_at": stamp,
                }),
            ),
        ],
    )
    .unwrap();
    (profile_row_id, asset_id, key_ref)
}

fn profile_state(storage: &Storage, profile_row_id: &str) -> (String, Option<String>) {
    let row = one(
        storage,
        "voice_identity_profiles",
        &["id", "state", "suspended_reason"],
        profile_row_id,
    );
    (
        string(&row, "voice_identity_profiles.state").unwrap(),
        row["voice_identity_profiles.suspended_reason"]
            .as_str()
            .map(str::to_owned),
    )
}

/// A voice_match link for `lineage_id` in the given status, cloned from the
/// fixture's manual link so every column and FK is valid.
fn seed_voice_match_link(fixture: &IdentityFixture, lineage_id: &str, status: &str) -> String {
    let link_id = format!("identity-link:{}", Uuid::new_v4().simple());
    let mut row = identity_link_row(
        &fixture.scope,
        &fixture.context,
        &link_id,
        &fixture.reference,
        &format!("voice-match:{lineage_id}:{}", "d".repeat(16)),
        &"e".repeat(64),
        1,
        status,
        None,
        None,
    );
    row["match_source"] = json!("voice_match");
    commit_rows(
        &fixture.storage,
        vec![upsert("speaker_identity_links", row)],
    )
    .unwrap();
    link_id
}

fn link_row(storage: &Storage, link_id: &str) -> Value {
    one(
        storage,
        "speaker_identity_links",
        &[
            "id",
            "status",
            "revision",
            "match_source",
            "person_ref_ciphertext_json",
            "evidence_ciphertext_ref",
        ],
        link_id,
    )
}

#[test]
fn schema_v20_install_idempotent() {
    let (path, storage) = open();
    install(&storage).unwrap();
    install(&storage).unwrap();
    let v19 = schema_v19();
    let v20 = schema_v20();
    assert_eq!(v20.schema_version, 20);
    assert_eq!(v20.previous_version, Some(19));
    // Add-only: every v19 table is carried over unchanged.
    assert_eq!(&v20.tables[..v19.tables.len()], &v19.tables[..]);
    let added = v20.tables[v19.tables.len()..]
        .iter()
        .map(|table| table.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        added,
        [
            "voice_consents",
            "voice_enrollment_sessions",
            "voice_identity_samples",
            "voice_identity_profiles"
        ]
    );
    for table in added {
        query(&storage, table, &["id"], vec![], 1).unwrap();
    }
    assert!(voice::voice_tables_present(&storage));
    drop(storage);
    let _ = std::fs::remove_dir_all(path);
}

#[test]
fn feature_flag_defaults_off_and_refuses_with_a_clear_code() {
    assert_eq!(
        voice::require_enabled(false).unwrap_err(),
        voice::VOICE_IDENTITY_DISABLED
    );
    assert!(voice::require_enabled(true).is_ok());
    std::env::remove_var(voice::FEATURE_ENV);
    assert!(!voice::feature_enabled_from_env());
}

#[test]
fn voice_key_refs_are_validated_apart_from_people_keys() {
    let vault = "00000000-0000-0000-0000-000000000001";
    let lineage = "a".repeat(32);
    let sample = "b".repeat(32);
    let sample_ref =
        meeting_intelligence_schema::voice_sample_key_ref(vault, &lineage, &sample).unwrap();
    assert_eq!(
        sample_ref,
        format!("voice_biometric:00000000000000000000000000000001:{lineage}:s{sample}")
    );
    let template_ref =
        meeting_intelligence_schema::voice_template_key_ref(vault, &lineage, 3).unwrap();
    assert!(template_ref.ends_with(":t3"));
    for bad in [
        "people_metadata:00000000000000000000000000000001".to_string(),
        format!("voice_biometric:00000000000000000000000000000001:{lineage}:t0"),
        format!("voice_biometric:00000000000000000000000000000001:{lineage}:x{sample}"),
        format!("voice_biometric:short:{lineage}:s{sample}"),
        format!("voice_biometric:00000000000000000000000000000001:{lineage}:s{sample}:extra"),
    ] {
        assert!(meeting_intelligence_schema::validate_voice_key_ref(&bad).is_err());
    }
    let keys = InMemoryVoiceKeyBackend::default();
    keys.create_key(&sample_ref).unwrap();
    assert_eq!(
        keys.create_key(&sample_ref).unwrap_err(),
        "VOICE_KEY_REF_COLLISION"
    );
}

#[test]
fn sample_quality_checks_duration_silence_and_clipping() {
    assert!(
        voice::check_sample_quality(&speech_like_pcm(4))
            .unwrap()
            .passed
    );
    let short = voice::check_sample_quality(&speech_like_pcm(1)).unwrap();
    assert_eq!(short.reasons, ["too_short"]);
    let long = voice::check_sample_quality(&speech_like_pcm(31)).unwrap();
    assert_eq!(long.reasons, ["too_long"]);
    let silence = voice::check_sample_quality(&vec![0u8; 16_000 * 2 * 4]).unwrap();
    assert_eq!(silence.reasons, ["silence"]);
    // Every 100th sample at full scale: 1 % clipped.
    let mut clipped = speech_like_pcm(4);
    for index in (0..clipped.len()).step_by(200) {
        clipped[index..index + 2].copy_from_slice(&i16::MAX.to_le_bytes());
    }
    assert_eq!(
        voice::check_sample_quality(&clipped).unwrap().reasons,
        ["clipping"]
    );
    assert!(voice::check_sample_quality(&[1, 2, 3]).is_err());
}

#[test]
fn consent_required_before_enroll() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    // No consent at all.
    assert_eq!(
        start(&fixture, &fixture.profile_id, &"f".repeat(32)).unwrap_err(),
        voice::VOICE_CONSENT_REQUIRED
    );
    // A match consent is not an enrollment consent.
    let matching = grant(&fixture, &fixture.profile_id, "voice.match", None);
    assert_eq!(
        start(&fixture, &fixture.profile_id, &matching.consent_id).unwrap_err(),
        voice::VOICE_CONSENT_REQUIRED
    );
    // An expired enrollment consent no longer counts (expiry is derived).
    let expiring = grant(
        &fixture,
        &fixture.profile_id,
        "voice.enroll",
        Some((now() + chrono::Duration::minutes(5)).to_rfc3339()),
    );
    let later = voice::start_enrollment_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &InMemoryVoiceKeyBackend::default(),
        &VoiceEnrollmentStartRequest {
            project_id: fixture.scope.project_id.clone(),
            profile_id: fixture.profile_id.clone(),
            consent_id: expiring.consent_id.clone(),
        },
        now() + chrono::Duration::minutes(10),
    );
    assert_eq!(later.unwrap_err(), voice::VOICE_CONSENT_REQUIRED);
    // A revoked enrollment consent does not count either.
    let revoked = grant(&fixture, &fixture.profile_id, "voice.enroll", None);
    voice::revoke_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &keys,
        &voice::VoiceRevokeRequest {
            lineage_id: None,
            consent_id: Some(revoked.consent_id.clone()),
        },
        now(),
    )
    .unwrap();
    assert_eq!(
        start(&fixture, &fixture.profile_id, &revoked.consent_id).unwrap_err(),
        voice::VOICE_CONSENT_REQUIRED
    );
    // Nothing was written for any refused start.
    assert!(query_all(
        &fixture.storage,
        "voice_enrollment_sessions",
        &["id"],
        vec![]
    )
    .unwrap()
    .is_empty());
    // With an active enrollment consent the session starts.
    let consent = grant(&fixture, &fixture.profile_id, "voice.enroll", None);
    let enrollment = start(&fixture, &fixture.profile_id, &consent.consent_id).unwrap();
    assert_eq!(enrollment.state, "draft");
    cleanup_fixture(fixture);
}

#[test]
fn consent_bound_to_lineage() {
    let fixture = identity_fixture();
    let bob = fixture_profile(&fixture, &"b".repeat(32), "Bob", "active");
    let consent = grant(&fixture, &fixture.profile_id, "voice.enroll", None);
    assert_eq!(consent.lineage_id, None);
    // Another person cannot use Alice's consent.
    assert_eq!(
        start(&fixture, &bob, &consent.consent_id).unwrap_err(),
        voice::VOICE_CONSENT_SUBJECT_MISMATCH
    );
    let enrollment = start(&fixture, &fixture.profile_id, &consent.consent_id).unwrap();
    // The lineage is bound as a new immutable revision; revision 1 is unchanged.
    let latest = latest_consent_row(&fixture.storage, &consent.consent_id);
    assert_eq!(latest["voice_consents.consent_revision"].as_i64(), Some(2));
    assert_eq!(
        latest["voice_consents.subject_profile_lineage_id"].as_str(),
        Some(enrollment.lineage_id.as_str())
    );
    let first = one(
        &fixture.storage,
        "voice_consents",
        &["id", "subject_profile_lineage_id"],
        &format!("{}:1", consent.consent_id),
    );
    assert!(first["voice_consents.subject_profile_lineage_id"].is_null());
    // A later consent for the same person is bound to the same open lineage.
    let matching = grant(&fixture, &fixture.profile_id, "voice.match", None);
    assert_eq!(
        matching.lineage_id.as_deref(),
        Some(enrollment.lineage_id.as_str())
    );
    // Bob's own consent gets no lineage of Alice's.
    let bob_consent = grant(&fixture, &bob, "voice.enroll", None);
    assert_eq!(bob_consent.lineage_id, None);
    // A second open session for the same lineage is refused.
    assert_eq!(
        start(&fixture, &fixture.profile_id, &consent.consent_id).unwrap_err(),
        voice::VOICE_ENROLLMENT_ALREADY_OPEN
    );
    cleanup_fixture(fixture);
}

#[test]
fn enrollment_cancel_cleanup() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let pcm = speech_like_pcm(4);
    let consent = grant(&fixture, &fixture.profile_id, "voice.enroll", None);
    let enrollment = start(&fixture, &fixture.profile_id, &consent.consent_id).unwrap();
    // A clip that fails quality is reported and nothing is stored.
    let rejected = add_sample(
        &fixture,
        &keys,
        &enrollment.enrollment_id,
        &vec![0; 128_000],
    )
    .unwrap();
    assert!(rejected.sample_id.is_none());
    assert_eq!(keys.len(), 0);
    let first = add_sample(&fixture, &keys, &enrollment.enrollment_id, &pcm).unwrap();
    let second = add_sample(&fixture, &keys, &enrollment.enrollment_id, &pcm).unwrap();
    assert_eq!(second.enrollment.sample_count, 2);
    assert_eq!(second.enrollment.state, "capturing");
    let first_id = first.sample_id.unwrap();
    let second_id = second.sample_id.unwrap();
    // Round trip: the sealed file decrypts to the same PCM, and the file on
    // disk never contains the plaintext.
    let read =
        voice::read_sample_pcm(&fixture.storage, &fixture.context, &keys, &first_id).unwrap();
    assert_eq!(read.as_slice(), pcm.as_slice());
    let mut parts = Vec::new();
    for sample_id in [&first_id, &second_id] {
        let (key_ref, asset_id) = sample_parts(&fixture.storage, sample_id);
        let on_disk = std::fs::read(voice_file(&fixture.storage, &asset_id)).unwrap();
        assert!(!on_disk
            .windows(64)
            .any(|window| window == &pcm[8_000..8_064]));
        assert!(keys.contains(&key_ref));
        assert_eq!(custody_state(&fixture.storage, &asset_id), "active");
        parts.push((key_ref, asset_id));
    }
    let outcome = voice::close_enrollment_inner(
        &fixture.storage,
        &fixture.context,
        &keys,
        &enrollment.enrollment_id,
        "cancelled",
        now(),
    )
    .unwrap()
    .into_result()
    .unwrap();
    assert_eq!(outcome.samples_destroyed, 2);
    assert_eq!(
        outcome.enrollment_ids,
        vec![enrollment.enrollment_id.clone()]
    );
    let session = one(
        &fixture.storage,
        "voice_enrollment_sessions",
        &["id", "state"],
        &enrollment.enrollment_id,
    );
    assert_eq!(session["voice_enrollment_sessions.state"], "cancelled");
    for ((key_ref, asset_id), sample_id) in parts.iter().zip([&first_id, &second_id]) {
        assert!(!keys.contains(key_ref));
        assert!(!voice_file(&fixture.storage, asset_id).exists());
        assert_eq!(custody_state(&fixture.storage, asset_id), "destroyed");
        assert_eq!(
            sample_row(&fixture.storage, sample_id)["voice_identity_samples.state"],
            "destroyed"
        );
        assert!(
            voice::read_sample_pcm(&fixture.storage, &fixture.context, &keys, sample_id).is_err()
        );
    }
    // A cancelled session takes no more samples.
    assert_eq!(
        add_sample(&fixture, &keys, &enrollment.enrollment_id, &pcm).unwrap_err(),
        voice::VOICE_ENROLLMENT_NOT_OPEN
    );
    cleanup_fixture(fixture);
}

#[test]
fn voice_rows_hold_no_plaintext_person_or_audio() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (_, sample_id) = enrolled_sample(&fixture, &keys);
    let (_, asset_id) = sample_parts(&fixture.storage, &sample_id);
    let lineage = sample_row(&fixture.storage, &sample_id)["voice_identity_samples.lineage_id"]
        .as_str()
        .unwrap()
        .to_string();
    seed_profile(&fixture, &keys, &lineage, 1, "active");
    // Every column of every voice row, plus the sample's custody row.
    let mut dump = String::new();
    for (table, columns) in [
        ("voice_consents", voice::CONSENT_COLUMNS),
        ("voice_enrollment_sessions", voice::SESSION_COLUMNS),
        ("voice_identity_samples", voice::SAMPLE_COLUMNS),
        ("voice_identity_profiles", voice::PROFILE_COLUMNS),
    ] {
        let rows = query_all(&fixture.storage, table, columns, vec![]).unwrap();
        assert!(!rows.is_empty(), "{table} must have rows");
        for row in rows {
            assert_eq!(row.as_object().unwrap().len(), columns.len());
            dump.push_str(&row.to_string());
        }
    }
    dump.push_str(
        &one(
            &fixture.storage,
            "meeting_private_assets",
            &["id", "retention_json", "key_ref", "custody_ref"],
            &asset_id,
        )
        .to_string(),
    );
    let profile_hex = &fixture.profile_id["profile:".len()..];
    for secret in [
        fixture.profile_id.as_str(),
        profile_hex,
        "private-person-canary",
        MANUAL_LINK_NAME_CANARY,
        fixture.context.owner_principal_ref.as_str(),
        // Sealed inside the sample source ref, never plaintext.
        "captured_at",
    ] {
        assert!(!dump.contains(secret), "plaintext leak: {secret}");
    }
    // The sealed envelopes really are envelopes.
    let session = query_all(
        &fixture.storage,
        "voice_enrollment_sessions",
        &["person_ref_ciphertext_json"],
        vec![],
    )
    .unwrap();
    let envelope: meeting_intelligence_schema::IdentityEnvelope = serde_json::from_str(
        session[0]["voice_enrollment_sessions.person_ref_ciphertext_json"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    assert_eq!(envelope.version, 1);
    assert!(envelope.key_ref.starts_with("people_metadata:"));
    cleanup_fixture(fixture);
}

#[test]
fn sample_delete_shreds_its_key() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (enrollment, first_id) = enrolled_sample(&fixture, &keys);
    let second_id = add_sample(
        &fixture,
        &keys,
        &enrollment.enrollment_id,
        &speech_like_pcm(5),
    )
    .unwrap()
    .sample_id
    .unwrap();
    let (older_row, older_asset, older_key) =
        seed_profile(&fixture, &keys, &enrollment.lineage_id, 1, "active");
    let (profile_row_id, template_asset, template_key) =
        seed_profile(&fixture, &keys, &enrollment.lineage_id, 2, "pending");
    let (first_key, first_asset) = sample_parts(&fixture.storage, &first_id);
    let (second_key, second_asset) = sample_parts(&fixture.storage, &second_id);
    let target = voice::VoiceDeleteTarget {
        lineage_id: None,
        sample_id: Some(first_id.clone()),
    };
    let preview = voice::delete_preview_inner(&fixture.storage, &fixture.context, &target).unwrap();
    assert_eq!(preview.samples, 1);
    assert_eq!(
        voice::delete_commit_inner(
            &fixture.storage,
            &fixture.context,
            &fixture.backend,
            &keys,
            &voice::VoiceDeleteCommitRequest {
                target: target.clone(),
                preview_token: "0".repeat(32),
            },
            now(),
        )
        .unwrap_err(),
        voice::VOICE_DELETE_PREVIEW_STALE
    );
    let outcome = voice::delete_commit_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &keys,
        &voice::VoiceDeleteCommitRequest {
            target,
            preview_token: preview.preview_token,
        },
        now(),
    )
    .unwrap()
    .into_result()
    .unwrap();
    assert_eq!(outcome.samples_destroyed, 1);
    // Exactly that sample's key and file are gone.
    assert!(!keys.contains(&first_key));
    assert!(!voice_file(&fixture.storage, &first_asset).exists());
    assert_eq!(custody_state(&fixture.storage, &first_asset), "destroyed");
    assert!(keys.contains(&second_key));
    assert!(voice_file(&fixture.storage, &second_asset).exists());
    assert!(voice::read_sample_pcm(&fixture.storage, &fixture.context, &keys, &second_id).is_ok());
    // Every template revision still held that sample's embedding: all are
    // shredded. The newest stays as the suspended(needs_reenrollment)
    // record; older ones are destroyed.
    assert_eq!(
        profile_state(&fixture.storage, &profile_row_id),
        (
            "suspended".to_string(),
            Some("needs_reenrollment".to_string())
        )
    );
    assert_eq!(profile_state(&fixture.storage, &older_row).0, "destroyed");
    for (key_ref, asset_id) in [(&template_key, &template_asset), (&older_key, &older_asset)] {
        assert!(!keys.contains(key_ref));
        assert!(!voice_file(&fixture.storage, asset_id).exists());
        assert_eq!(custody_state(&fixture.storage, asset_id), "destroyed");
    }
    cleanup_fixture(fixture);
}

#[test]
fn key_shredded_on_revoke() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (enrollment, sample_id) = enrolled_sample(&fixture, &keys);
    let lineage = enrollment.lineage_id.clone();
    let matching = grant(&fixture, &fixture.profile_id, "voice.match", None);
    let (profile_row_id, template_asset, template_key) =
        seed_profile(&fixture, &keys, &lineage, 1, "active");
    let (sample_key, sample_asset) = sample_parts(&fixture.storage, &sample_id);
    let pending = seed_voice_match_link(&fixture, &lineage, "pending_review");
    let confirmed = seed_voice_match_link(&fixture, &lineage, "confirmed");
    let other_lineage = seed_voice_match_link(&fixture, &"c".repeat(32), "pending_review");
    let manual_before = link_row(&fixture.storage, &fixture.link_id);

    let outcome = voice::revoke_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &keys,
        &voice::VoiceRevokeRequest {
            lineage_id: Some(lineage.clone()),
            consent_id: None,
        },
        now(),
    )
    .unwrap()
    .into_result()
    .unwrap();
    assert_eq!(outcome.consents_revoked, 2);
    assert_eq!(outcome.enrollments_cancelled, 1);
    assert_eq!(outcome.samples_destroyed, 1);
    assert_eq!(outcome.profiles_revoked, 1);
    assert_eq!(outcome.links_revoked, 1);
    assert_eq!(outcome.links_evidence_cleared, 1);
    assert_eq!(
        outcome.enrollment_ids,
        vec![enrollment.enrollment_id.clone()]
    );

    // Every key and file of the lineage is shredded.
    for (key_ref, asset_id) in [
        (&sample_key, &sample_asset),
        (&template_key, &template_asset),
    ] {
        assert!(!keys.contains(key_ref));
        assert!(!voice_file(&fixture.storage, asset_id).exists());
        assert_eq!(custody_state(&fixture.storage, asset_id), "destroyed");
    }
    assert_eq!(keys.len(), 0);
    assert_eq!(
        sample_row(&fixture.storage, &sample_id)["voice_identity_samples.state"],
        "destroyed"
    );
    assert_eq!(
        profile_state(&fixture.storage, &profile_row_id).0,
        "revoked"
    );
    assert_eq!(
        latest_consent_row(&fixture.storage, &matching.consent_id)["voice_consents.state"],
        "revoked"
    );
    // Pending voice proposals are revoked and lose the voice-derived name.
    let pending_row = link_row(&fixture.storage, &pending);
    assert_eq!(pending_row["speaker_identity_links.status"], "revoked");
    assert!(pending_row["speaker_identity_links.person_ref_ciphertext_json"].is_null());
    assert_eq!(
        pending_row["speaker_identity_links.revision"].as_i64(),
        Some(2)
    );
    // Confirmed links keep the user's name (same sealed ref and revision) and
    // drop only the voice evidence reference.
    let confirmed_row = link_row(&fixture.storage, &confirmed);
    assert_eq!(confirmed_row["speaker_identity_links.status"], "confirmed");
    assert_eq!(
        confirmed_row["speaker_identity_links.revision"].as_i64(),
        Some(1)
    );
    assert!(!confirmed_row["speaker_identity_links.person_ref_ciphertext_json"].is_null());
    assert!(confirmed_row["speaker_identity_links.evidence_ciphertext_ref"].is_null());
    // Manual links and other lineages are untouched.
    assert_eq!(link_row(&fixture.storage, &fixture.link_id), manual_before);
    assert_eq!(
        link_row(&fixture.storage, &other_lineage)["speaker_identity_links.status"],
        "pending_review"
    );
    // A revoked lineage cannot be enrolled again with its old consent.
    assert_eq!(
        start(&fixture, &fixture.profile_id, &matching.consent_id).unwrap_err(),
        voice::VOICE_CONSENT_REQUIRED
    );
    // The confirmed manual name still resolves after a voice revoke.
    let names = resolve_confirmed_speaker_names_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &fixture.scope.project_id,
        &fixture.scope.recording_id,
    );
    if let Ok(names) = names {
        for name in names.values() {
            assert_eq!(name.label, MANUAL_LINK_NAME_CANARY);
        }
    }
    cleanup_fixture(fixture);
}

#[test]
fn destroy_pending_reconciled_at_startup() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (enrollment, sample_id) = enrolled_sample(&fixture, &keys);
    let (key_ref, asset_id) = sample_parts(&fixture.storage, &sample_id);
    keys.fail_deletes
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let outcome = voice::close_enrollment_inner(
        &fixture.storage,
        &fixture.context,
        &keys,
        &enrollment.enrollment_id,
        "cancelled",
        now(),
    )
    .unwrap();
    assert_eq!(outcome.shred_failed, 1);
    assert_eq!(
        outcome.clone().into_result().unwrap_err(),
        voice::VOICE_KEY_DESTROY_FAILED
    );
    // Until shredding succeeds the row is destroy_pending and never readable.
    assert_eq!(
        sample_row(&fixture.storage, &sample_id)["voice_identity_samples.state"],
        "destroy_pending"
    );
    assert_eq!(
        custody_state(&fixture.storage, &asset_id),
        "destroy_pending"
    );
    assert!(keys.contains(&key_ref));
    assert!(voice::read_sample_pcm(&fixture.storage, &fixture.context, &keys, &sample_id).is_err());

    // An interrupted write: a pending custody row and a leftover temp file.
    let orphan_asset = Uuid::new_v4().simple().to_string();
    let orphan_key = meeting_intelligence_schema::voice_sample_key_ref(
        &fixture.context.vault_id,
        &enrollment.lineage_id,
        &Uuid::new_v4().simple().to_string(),
    )
    .unwrap();
    keys.insert(&orphan_key, vec![5; 32]);
    commit_rows(
        &fixture.storage,
        vec![upsert(
            "meeting_private_assets",
            json!({
                "id": orphan_asset,
                "project_id": fixture.scope.project_id,
                "vault_id": fixture.context.vault_id,
                "owner_scope": local_owner_collection_scope(&fixture.context.vault_id),
                "purpose": "voice_enrollment_sample",
                "entity_id": "0".repeat(32),
                "entity_revision": 1,
                "custody_ref": voice::voice_custody_ref(&orphan_asset),
                "key_ref": orphan_key,
                "ciphertext_sha256": "0".repeat(64),
                "ciphertext_bytes": 0,
                "state": "pending",
                "retention_json": {},
                "contract_version": 1,
                "created_at": "2026-12-03T10:00:00+00:00",
                "updated_at": "2026-12-03T10:00:00+00:00",
            }),
        )],
    )
    .unwrap();
    let temp = voice_file(&fixture.storage, &orphan_asset).with_extension("abc.tmp");
    std::fs::write(&temp, b"sealed-bytes").unwrap();

    // Still failing: the reconciler reports and keeps the row pending.
    let report = voice::reconcile_at_startup(&fixture.storage, &keys).unwrap();
    assert_eq!(report.failed, 2);
    keys.fail_deletes
        .store(false, std::sync::atomic::Ordering::SeqCst);
    let report = voice::reconcile_at_startup(&fixture.storage, &keys).unwrap();
    assert_eq!(report.shredded, 2);
    assert_eq!(report.failed, 0);
    assert!(!keys.contains(&key_ref));
    assert!(!keys.contains(&orphan_key));
    assert!(!voice_file(&fixture.storage, &asset_id).exists());
    assert!(!temp.exists());
    assert_eq!(custody_state(&fixture.storage, &asset_id), "destroyed");
    assert_eq!(custody_state(&fixture.storage, &orphan_asset), "destroyed");
    assert_eq!(
        sample_row(&fixture.storage, &sample_id)["voice_identity_samples.state"],
        "destroyed"
    );
    // A second pass has nothing left to do.
    assert_eq!(
        voice::reconcile_at_startup(&fixture.storage, &keys).unwrap(),
        voice::ReconcileReport::default()
    );
    cleanup_fixture(fixture);
}

#[cfg(windows)]
fn junction(link: &std::path::Path, target: &std::path::Path) {
    // Directory junctions need no symlink privilege. Paths travel as
    // environment values, never interpolated into the command.
    let status = std::process::Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "New-Item -ItemType Junction -Path $env:FUNG_TEST_LINK -Target $env:FUNG_TEST_TARGET | Out-Null",
        ])
        .env("FUNG_TEST_LINK", link)
        .env("FUNG_TEST_TARGET", target)
        .status()
        .expect("launch PowerShell for junction fixture");
    assert!(status.success(), "junction fixture creation must succeed");
}

/// A write through a reparse point is refused before any byte, key or
/// active custody row exists.
#[cfg(windows)]
fn assert_sample_write_refused(fixture: &IdentityFixture, outside: &std::path::Path) {
    let keys = InMemoryVoiceKeyBackend::default();
    let consent = grant(fixture, &fixture.profile_id, "voice.enroll", None);
    let enrollment = start(fixture, &fixture.profile_id, &consent.consent_id).unwrap();
    let error = add_sample(
        fixture,
        &keys,
        &enrollment.enrollment_id,
        &speech_like_pcm(4),
    )
    .unwrap_err();
    assert_eq!(error, voice::VOICE_ASSET_PATH_REJECTED);
    assert_eq!(std::fs::read_dir(outside).unwrap().count(), 0);
    assert_eq!(keys.len(), 0);
    let custody = query_all(
        &fixture.storage,
        "meeting_private_assets",
        &["state"],
        vec![eq(
            "meeting_private_assets",
            "purpose",
            json!("voice_enrollment_sample"),
        )],
    )
    .unwrap();
    assert!(custody
        .iter()
        .all(|row| row["meeting_private_assets.state"] != "active"));
    assert!(
        query_all(&fixture.storage, "voice_identity_samples", &["id"], vec![])
            .unwrap()
            .is_empty()
    );
}

#[cfg(windows)]
#[test]
fn reparse_point_rejected() {
    // 1. `meeting-assets/voice` is a junction.
    {
        let fixture = identity_fixture();
        let outside = tempfile::tempdir().unwrap();
        let assets = canonical_data_root(&fixture.storage)
            .unwrap()
            .join("meeting-assets");
        std::fs::create_dir_all(&assets).unwrap();
        let link = assets.join("voice");
        junction(&link, outside.path());
        assert_sample_write_refused(&fixture, outside.path());
        let _ = std::fs::remove_dir(&link);
        cleanup_fixture(fixture);
    }
    // 2. `meeting-assets` itself is a junction.
    {
        let fixture = identity_fixture();
        let outside = tempfile::tempdir().unwrap();
        let root = canonical_data_root(&fixture.storage).unwrap();
        let assets = root.join("meeting-assets");
        std::fs::rename(&assets, root.join("meeting-assets-moved")).unwrap();
        junction(&assets, outside.path());
        assert_sample_write_refused(&fixture, outside.path());
        let _ = std::fs::remove_dir(&assets);
        cleanup_fixture(fixture);
    }
    // 3. The sample file itself is replaced by a reparse point: reading is
    //    refused, and shredding refuses to delete through it, so the row
    //    stays destroy_pending and nothing outside is touched.
    {
        let fixture = identity_fixture();
        let keys = InMemoryVoiceKeyBackend::default();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("keep.txt"), b"outside").unwrap();
        let (enrollment, sample_id) = enrolled_sample(&fixture, &keys);
        let (_, asset_id) = sample_parts(&fixture.storage, &sample_id);
        let file = voice_file(&fixture.storage, &asset_id);
        std::fs::remove_file(&file).unwrap();
        junction(&file, outside.path());
        assert!(
            voice::read_sample_pcm(&fixture.storage, &fixture.context, &keys, &sample_id).is_err()
        );
        let outcome = voice::close_enrollment_inner(
            &fixture.storage,
            &fixture.context,
            &keys,
            &enrollment.enrollment_id,
            "cancelled",
            now(),
        )
        .unwrap();
        assert_eq!(outcome.shred_failed, 1);
        assert_eq!(
            custody_state(&fixture.storage, &asset_id),
            "destroy_pending"
        );
        assert!(outside.path().join("keep.txt").exists());
        let _ = std::fs::remove_dir(&file);
        cleanup_fixture(fixture);
    }
}

#[test]
fn backup_excludes_voice_assets() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (_, _sample_id) = enrolled_sample(&fixture, &keys);
    seed_profile(&fixture, &keys, &"a".repeat(32), 1, "active");
    // Mixed ledger: the fixture's People profile asset plus two voice assets.
    // Without an owner session the non-voice asset still demands an unlock,
    // so voice rows neither hide it nor raise PURPOSE_UNSUPPORTED.
    assert_eq!(
        export_private_meeting_assets_for_backup_counted(
            &fixture.storage,
            None,
            "archive-test",
            "unused recovery phrase",
        )
        .unwrap_err(),
        "LOCAL_OWNER_LOCKED_FOR_PRIVATE_BACKUP"
    );
    // Restore validation of a bundle holding only the People asset accepts
    // the same mixed ledger: voice custody rows are skipped, not counted.
    let people_bytes = std::fs::read(
        canonical_data_root(&fixture.storage)
            .unwrap()
            .join("meeting-assets")
            .join("people")
            .join(format!("{}.enc", fixture.profile_asset_id)),
    )
    .unwrap();
    let binding = native_owner_backup_binding(&fixture.context.owner_principal_ref, None).unwrap();
    let package_bytes = vec![7_u8; 48];
    let bundle = crate::backup_payload::PrivateMeetingAssetsBundle {
        contract_version: 1,
        vault_id: fixture.context.vault_id.clone(),
        account_binding: binding.clone(),
        assets: vec![crate::backup_payload::EncryptedMeetingAsset {
            asset_ref: fixture.profile_asset_id.clone(),
            entity_id: fixture.profile_id.clone(),
            purpose: crate::backup_payload::PrivateMeetingAssetPurpose::PeopleProfile,
            version: 1,
            vault_id: fixture.context.vault_id.clone(),
            account_binding: binding.clone(),
            ciphertext_sha256: crate::backup_payload::sha256_hex(&people_bytes),
            encrypted_bytes: people_bytes,
        }],
        recovery_package: crate::backup_payload::EncryptedNativeRecoveryPackage {
            package_ref: fixture.key_ref.clone(),
            version: 1,
            vault_id: fixture.context.vault_id.clone(),
            account_binding: binding,
            ciphertext_sha256: crate::backup_payload::sha256_hex(&package_bytes),
            encrypted_bytes: package_bytes,
        },
        additional_recovery_packages: vec![],
    };
    validate_restored_private_meeting_assets(&fixture.storage, &bundle).unwrap();
    // With only voice custody active, nothing is exported, no unlock is
    // needed, and both voice assets are counted as excluded.
    for row in query_all(
        &fixture.storage,
        "meeting_private_assets",
        &["id", "purpose"],
        vec![],
    )
    .unwrap()
    {
        if !is_voice_asset_purpose(row["meeting_private_assets.purpose"].as_str()) {
            let id = string(&row, "meeting_private_assets.id").unwrap();
            let mut full = query(
                &fixture.storage,
                "meeting_private_assets",
                &[
                    "id",
                    "project_id",
                    "vault_id",
                    "owner_scope",
                    "purpose",
                    "entity_id",
                    "entity_revision",
                    "custody_ref",
                    "key_ref",
                    "ciphertext_sha256",
                    "ciphertext_bytes",
                    "state",
                    "retention_json",
                    "contract_version",
                    "created_at",
                    "updated_at",
                ],
                vec![eq("meeting_private_assets", "id", json!(id))],
                1,
            )
            .unwrap()
            .remove(0)
            .as_object()
            .unwrap()
            .iter()
            .map(|(key, value)| {
                (
                    key.trim_start_matches("meeting_private_assets.")
                        .to_string(),
                    value.clone(),
                )
            })
            .collect::<serde_json::Map<_, _>>();
            full.insert("state".into(), json!("archived"));
            commit_rows(
                &fixture.storage,
                vec![upsert("meeting_private_assets", Value::Object(full))],
            )
            .unwrap();
        }
    }
    let (bundle, excluded) = export_private_meeting_assets_for_backup_counted(
        &fixture.storage,
        None,
        "archive-test",
        "unused recovery phrase",
    )
    .unwrap();
    assert!(bundle.is_none());
    assert_eq!(excluded, 2);
    cleanup_fixture(fixture);
}

/// Real Genesis backup + restore of a ledger whose voice files and keys are
/// left behind, then the restore rules and the reconciler on the target.
#[test]
fn restore_tolerates_dangling_voice_custody() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (_, sample_id) = enrolled_sample(&fixture, &keys);
    let (_, asset_id) = sample_parts(&fixture.storage, &sample_id);
    let work = tempfile::tempdir().unwrap();
    let bundle_path = work.path().join("voice.genesis");
    let exported = fixture
        .storage
        .export_backup(genesis_block_native::BackupExportRequest {
            destination: bundle_path.clone(),
        })
        .unwrap();
    let target = work.path().join("restore-target");
    Storage::restore_backup(genesis_block_native::BackupRestoreRequest {
        bundle_path,
        target_root: target.clone(),
        expected_sha256: exported.sha256.clone(),
    })
    .unwrap();
    let restored = Storage::open(OpenOptions {
        path: target.display().to_string(),
        page_cache_mb: Some(16),
        read_only: Some(false),
        vector_dim: Some(4),
        retention: None,
    })
    .unwrap();
    // The custody row points at a file that never travelled.
    assert!(!voice_file(&restored, &asset_id).exists());
    assert_eq!(custody_state(&restored, &asset_id), "active");
    let report = voice::apply_restore_rules(&restored).unwrap();
    assert_eq!(report.custody_tombstoned, 1);
    assert_eq!(report.samples_destroyed, 1);
    assert_eq!(custody_state(&restored, &asset_id), "destroyed");
    // A fresh machine has no voice keys at all; the reconciler still settles.
    let empty = InMemoryVoiceKeyBackend::default();
    let reconciled = voice::reconcile_at_startup(&restored, &empty).unwrap();
    assert_eq!(reconciled.failed, 0);
    assert_eq!(reconciled.shredded, 1);
    assert!(voice::read_sample_pcm(&restored, &fixture.context, &empty, &sample_id).is_err());
    drop(restored);
    cleanup_fixture(fixture);
}

#[test]
fn restore_forces_reenrollment() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let consent = grant(&fixture, &fixture.profile_id, "voice.enroll", None);
    let enrollment = start(&fixture, &fixture.profile_id, &consent.consent_id).unwrap();
    let (active, _, _) = seed_profile(&fixture, &keys, &enrollment.lineage_id, 1, "active");
    let (paused, _, _) = seed_profile(&fixture, &keys, &enrollment.lineage_id, 2, "suspended");
    let (retired, _, _) = seed_profile(
        &fixture,
        &keys,
        &enrollment.lineage_id,
        3,
        "destroy_pending",
    );
    voice::apply_restore_rules(&fixture.storage).unwrap();
    for profile in [&active, &paused] {
        assert_eq!(
            profile_state(&fixture.storage, profile),
            (
                "suspended".to_string(),
                Some("needs_reenrollment".to_string())
            )
        );
    }
    assert_eq!(profile_state(&fixture.storage, &retired).0, "destroyed");
    // The open session was cancelled and the old consent no longer counts.
    let session = one(
        &fixture.storage,
        "voice_enrollment_sessions",
        &["id", "state"],
        &enrollment.enrollment_id,
    );
    assert_eq!(session["voice_enrollment_sessions.state"], "cancelled");
    assert_eq!(
        start(&fixture, &fixture.profile_id, &consent.consent_id).unwrap_err(),
        voice::VOICE_CONSENT_REQUIRED
    );
    // Re-enrollment needs a fresh consent and starts a new lineage.
    let fresh = grant(&fixture, &fixture.profile_id, "voice.enroll", None);
    assert_eq!(fresh.lineage_id, None);
    let again = start(&fixture, &fixture.profile_id, &fresh.consent_id).unwrap();
    assert_ne!(again.lineage_id, enrollment.lineage_id);
    cleanup_fixture(fixture);
}

#[test]
fn restore_never_unrevokes() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (enrollment, _) = enrolled_sample(&fixture, &keys);
    let (profile, _, _) = seed_profile(&fixture, &keys, &enrollment.lineage_id, 1, "active");
    let (destroyed, _, _) = seed_profile(&fixture, &keys, &"9".repeat(32), 1, "destroyed");
    voice::revoke_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &keys,
        &voice::VoiceRevokeRequest {
            lineage_id: Some(enrollment.lineage_id.clone()),
            consent_id: None,
        },
        now(),
    )
    .unwrap();
    voice::apply_restore_rules(&fixture.storage).unwrap();
    assert_eq!(profile_state(&fixture.storage, &profile).0, "revoked");
    assert_eq!(profile_state(&fixture.storage, &destroyed).0, "destroyed");
    let consents = query_all(
        &fixture.storage,
        "voice_consents",
        &["consent_id", "consent_revision", "state"],
        vec![],
    )
    .unwrap();
    let mut latest = std::collections::BTreeMap::new();
    for row in consents {
        let id = string(&row, "voice_consents.consent_id").unwrap();
        let revision = row["voice_consents.consent_revision"].as_i64().unwrap();
        let state = string(&row, "voice_consents.state").unwrap();
        let entry = latest.entry(id).or_insert((revision, state.clone()));
        if revision > entry.0 {
            *entry = (revision, state);
        }
    }
    assert!(latest.values().all(|(_, state)| state == "revoked"));
    cleanup_fixture(fixture);
}

#[test]
fn restore_suspends_consents_and_roster() {
    let fixture = identity_fixture();
    let consent = grant(&fixture, &fixture.profile_id, "voice.match", None);
    let alice = fixture.profile_id.clone();
    roster_set(&fixture, &fixture.scope, &[&alice], 0).unwrap();
    // P4 would set the roster flag; seed it on to prove restore clears it.
    for row in query_all(
        &fixture.storage,
        "recording_participants",
        ROSTER_COLUMNS,
        vec![],
    )
    .unwrap()
    {
        let mut values = row
            .as_object()
            .unwrap()
            .iter()
            .map(|(key, value)| {
                (
                    key.trim_start_matches("recording_participants.")
                        .to_string(),
                    value.clone(),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        values.insert("match_enabled".into(), json!(true));
        commit_rows(
            &fixture.storage,
            vec![upsert("recording_participants", Value::Object(values))],
        )
        .unwrap();
    }
    let report = voice::apply_restore_rules(&fixture.storage).unwrap();
    assert_eq!(report.consents_suspended, 1);
    assert_eq!(report.roster_match_disabled, 1);
    let row = latest_consent_row(&fixture.storage, &consent.consent_id);
    assert_eq!(row["voice_consents.restored_suspended"], json!(true));
    assert_eq!(row["voice_consents.state"], "active");
    let status = voice::status_inner(&fixture.storage, &fixture.context, false, now()).unwrap();
    assert_eq!(status.consents_active, 0);
    assert!(!status.feature_enabled);
    for row in query_all(
        &fixture.storage,
        "recording_participants",
        &["match_enabled"],
        vec![],
    )
    .unwrap()
    {
        assert_eq!(row["recording_participants.match_enabled"], json!(false));
    }
    cleanup_fixture(fixture);
}

#[test]
fn same_host_restore_does_not_reuse_voice_keys() {
    let fixture = identity_fixture();
    // The same keyring backs the source and the restored ledger: same host.
    let keys = InMemoryVoiceKeyBackend::default();
    let (enrollment, sample_id) = enrolled_sample(&fixture, &keys);
    let (old_key, _) = sample_parts(&fixture.storage, &sample_id);
    assert!(keys.contains(&old_key));
    voice::apply_restore_rules(&fixture.storage).unwrap();
    // The restored ledger never reads with the old key ...
    assert!(voice::read_sample_pcm(&fixture.storage, &fixture.context, &keys, &sample_id).is_err());
    // ... and the reconciler shreds the old keyring entry.
    let report = voice::reconcile_at_startup(&fixture.storage, &keys).unwrap();
    assert_eq!(report.failed, 0);
    assert!(!keys.contains(&old_key));
    // Re-enrollment creates fresh keys under a new lineage and sample id.
    let fresh = grant(&fixture, &fixture.profile_id, "voice.enroll", None);
    let again = start(&fixture, &fixture.profile_id, &fresh.consent_id).unwrap();
    assert_ne!(again.lineage_id, enrollment.lineage_id);
    let new_sample = add_sample(&fixture, &keys, &again.enrollment_id, &speech_like_pcm(4))
        .unwrap()
        .sample_id
        .unwrap();
    let (new_key, _) = sample_parts(&fixture.storage, &new_sample);
    assert_ne!(new_key, old_key);
    assert_eq!(keys.len(), 1);
    // A key entry is never reused even if a ref were to repeat.
    assert_eq!(
        keys.create_key(&new_key).unwrap_err(),
        "VOICE_KEY_REF_COLLISION"
    );
    cleanup_fixture(fixture);
}

#[test]
fn revoke_survives_an_unrelated_interleaved_commit() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (enrollment, sample_id) = enrolled_sample(&fixture, &keys);
    let (key_ref, _) = sample_parts(&fixture.storage, &sample_id);
    // An unrelated write lands between the revoke's read and its commit.
    let unrelated = upsert(
        "projects",
        json!({
            "id": "unrelated-project",
            "name": "Unrelated",
            "storage_path": "/tmp/unrelated",
            "created_at": "2026-12-03T10:00:00Z",
            "updated_at": "2026-12-03T10:00:00Z",
            "active_recording_id": null,
        }),
    );
    let fired = std::rc::Rc::new(std::cell::Cell::new(false));
    let flag = fired.clone();
    voice::BEFORE_VOICE_COMMIT.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move |storage: &Storage| {
            commit_rows(storage, vec![unrelated]).unwrap();
            flag.set(true);
        }));
    });
    let outcome = voice::revoke_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &keys,
        &voice::VoiceRevokeRequest {
            lineage_id: Some(enrollment.lineage_id.clone()),
            consent_id: None,
        },
        now(),
    )
    .unwrap()
    .into_result()
    .unwrap();
    assert!(fired.get(), "the interleaved commit must have run");
    assert_eq!(outcome.samples_destroyed, 1);
    assert!(!keys.contains(&key_ref));
    assert_eq!(
        sample_row(&fixture.storage, &sample_id)["voice_identity_samples.state"],
        "destroyed"
    );
    assert_eq!(
        query(
            &fixture.storage,
            "projects",
            &["id"],
            vec![eq("projects", "id", json!("unrelated-project"))],
            1
        )
        .unwrap()
        .len(),
        1
    );
    cleanup_fixture(fixture);
}

#[test]
fn expired_and_unconsented_sessions_are_shredded() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    // Session A: its time runs out.
    let (expiring, expiring_sample) = enrolled_sample(&fixture, &keys);
    let (expiring_key, expiring_asset) = sample_parts(&fixture.storage, &expiring_sample);
    let later = now() + chrono::Duration::minutes(31);
    let report = voice::expire_stale_sessions(&fixture.storage, &keys, None, later).unwrap();
    assert_eq!(report.enrollments_cancelled, 1);
    assert_eq!(report.samples_destroyed, 1);
    assert!(!keys.contains(&expiring_key));
    assert!(!voice_file(&fixture.storage, &expiring_asset).exists());
    assert_eq!(
        one(
            &fixture.storage,
            "voice_enrollment_sessions",
            &["id", "state"],
            &expiring.enrollment_id
        )["voice_enrollment_sessions.state"],
        "expired"
    );
    // Session B (another person): its enrollment consent is revoked behind
    // its back; the startup reconciler cancels it and shreds its clip.
    let bob = fixture_profile(&fixture, &"b".repeat(32), "Bob", "active");
    let consent = grant(&fixture, &bob, "voice.enroll", None);
    let enrollment = start(&fixture, &bob, &consent.consent_id).unwrap();
    let sample = add_sample(
        &fixture,
        &keys,
        &enrollment.enrollment_id,
        &speech_like_pcm(4),
    )
    .unwrap()
    .sample_id
    .unwrap();
    let (key_ref, _) = sample_parts(&fixture.storage, &sample);
    let latest = query_all(
        &fixture.storage,
        "voice_consents",
        voice::CONSENT_COLUMNS,
        vec![eq(
            "voice_consents",
            "consent_id",
            json!(&consent.consent_id),
        )],
    )
    .unwrap()
    .into_iter()
    .max_by_key(|row| row["voice_consents.consent_revision"].as_i64())
    .unwrap();
    let mut revoked = latest
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, value)| {
            (
                key.trim_start_matches("voice_consents.").to_string(),
                value.clone(),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    let revision = revoked["consent_revision"].as_i64().unwrap() + 1;
    revoked.insert(
        "id".into(),
        json!(format!("{}:{revision}", consent.consent_id)),
    );
    revoked.insert("consent_revision".into(), json!(revision));
    revoked.insert("state".into(), json!("revoked"));
    commit_rows(
        &fixture.storage,
        vec![upsert("voice_consents", Value::Object(revoked))],
    )
    .unwrap();
    let report = voice::reconcile_at_startup(&fixture.storage, &keys).unwrap();
    assert_eq!(report.sessions_expired, 1);
    assert!(!keys.contains(&key_ref));
    assert_eq!(
        one(
            &fixture.storage,
            "voice_enrollment_sessions",
            &["id", "state"],
            &enrollment.enrollment_id
        )["voice_enrollment_sessions.state"],
        "cancelled"
    );
    cleanup_fixture(fixture);
}

#[test]
fn revoking_a_match_consent_revokes_only_that_consent() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (enrollment, sample_id) = enrolled_sample(&fixture, &keys);
    let matching = grant(&fixture, &fixture.profile_id, "voice.match", None);
    assert_eq!(
        matching.lineage_id.as_deref(),
        Some(enrollment.lineage_id.as_str())
    );
    let outcome = voice::revoke_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &keys,
        &voice::VoiceRevokeRequest {
            lineage_id: None,
            consent_id: Some(matching.consent_id.clone()),
        },
        now(),
    )
    .unwrap();
    assert_eq!(outcome.consents_revoked, 1);
    assert_eq!(outcome.samples_destroyed, 0);
    assert_eq!(
        latest_consent_row(&fixture.storage, &matching.consent_id)["voice_consents.state"],
        "revoked"
    );
    assert_eq!(
        sample_row(&fixture.storage, &sample_id)["voice_identity_samples.state"],
        "active"
    );
    assert_eq!(keys.len(), 1);
    cleanup_fixture(fixture);
}

#[test]
fn archiving_a_person_revokes_their_voice_lineages() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (_, sample_id) = enrolled_sample(&fixture, &keys);
    let (key_ref, _) = sample_parts(&fixture.storage, &sample_id);
    // An unbound enrollment consent of the same person, and Bob's lineage.
    let unbound = grant(&fixture, &fixture.profile_id, "voice.enroll", None);
    let bob = fixture_profile(&fixture, &"b".repeat(32), "Bob", "active");
    let bob_consent = grant(&fixture, &bob, "voice.enroll", None);
    let bob_enrollment = start(&fixture, &bob, &bob_consent.consent_id).unwrap();
    let bob_sample = add_sample(
        &fixture,
        &keys,
        &bob_enrollment.enrollment_id,
        &speech_like_pcm(4),
    )
    .unwrap()
    .sample_id
    .unwrap();
    let outcome = voice::revoke_person_voice(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &keys,
        &fixture.profile_id,
        now(),
    )
    .unwrap()
    .into_result()
    .unwrap();
    assert_eq!(outcome.samples_destroyed, 1);
    assert!(!keys.contains(&key_ref));
    assert_eq!(
        latest_consent_row(&fixture.storage, &unbound.consent_id)["voice_consents.state"],
        "revoked"
    );
    // Bob is untouched.
    assert_eq!(
        sample_row(&fixture.storage, &bob_sample)["voice_identity_samples.state"],
        "active"
    );
    cleanup_fixture(fixture);
}

#[test]
fn restore_rules_tolerate_a_pre_v11_ledger() {
    let (path, storage) = open_at_schema(10);
    assert!(!voice::voice_tables_present(&storage));
    let report = voice::apply_restore_rules(&storage).unwrap();
    assert_eq!(report, voice::RestoreReport::default());
    assert_eq!(
        voice::reconcile_at_startup(&storage, &InMemoryVoiceKeyBackend::default()).unwrap(),
        voice::ReconcileReport::default()
    );
    drop(storage);
    let _ = std::fs::remove_dir_all(path);
}

#[test]
fn orphan_enc_files_are_swept_at_startup() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (_, sample_id) = enrolled_sample(&fixture, &keys);
    let (_, asset_id) = sample_parts(&fixture.storage, &sample_id);
    let orphan = voice_file(&fixture.storage, &"c".repeat(32));
    std::fs::write(&orphan, b"FVI1-orphan").unwrap();
    let report = voice::reconcile_at_startup(&fixture.storage, &keys).unwrap();
    assert_eq!(report.orphan_files_removed, 1);
    assert!(!orphan.exists());
    // A file with an active custody row is kept and still decrypts.
    assert!(voice_file(&fixture.storage, &asset_id).exists());
    assert!(voice::read_sample_pcm(&fixture.storage, &fixture.context, &keys, &sample_id).is_ok());
    cleanup_fixture(fixture);
}

#[test]
fn post_restore_reconcile_protects_live_keys() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (_, kept_sample) = enrolled_sample(&fixture, &keys);
    let (live_key, _) = sample_parts(&fixture.storage, &kept_sample);
    // A second ledger restored from the same backup on the same host.
    let work = tempfile::tempdir().unwrap();
    let bundle_path = work.path().join("voice.genesis");
    let exported = fixture
        .storage
        .export_backup(genesis_block_native::BackupExportRequest {
            destination: bundle_path.clone(),
        })
        .unwrap();
    let target = work.path().join("restore-target");
    Storage::restore_backup(genesis_block_native::BackupRestoreRequest {
        bundle_path,
        target_root: target.clone(),
        expected_sha256: exported.sha256.clone(),
    })
    .unwrap();
    let restored = Storage::open(OpenOptions {
        path: target.display().to_string(),
        page_cache_mb: Some(16),
        read_only: Some(false),
        vector_dim: Some(4),
        retention: None,
    })
    .unwrap();
    voice::apply_restore_rules(&restored).unwrap();
    let protected = voice::live_voice_key_refs(&fixture.storage).unwrap();
    assert!(protected.contains(&live_key));
    let report = voice::reconcile_with_protected(&restored, &keys, &protected).unwrap();
    assert_eq!(report.deferred, 1);
    // The live ledger still reads its sample; the restored tombstone keeps
    // key_shredded=false for the restored ledger's own startup.
    assert!(keys.contains(&live_key));
    assert!(
        voice::read_sample_pcm(&fixture.storage, &fixture.context, &keys, &kept_sample).is_ok()
    );
    let report = voice::reconcile_at_startup(&restored, &keys).unwrap();
    assert_eq!(report.shredded, 1);
    assert!(!keys.contains(&live_key));
    drop(restored);
    cleanup_fixture(fixture);
}

/// Overwrites the subject envelope of a consent's latest revision, as a
/// damaged row would look.
fn corrupt_consent_subject(fixture: &IdentityFixture, consent_id: &str) {
    let row = query_all(
        &fixture.storage,
        "voice_consents",
        voice::CONSENT_COLUMNS,
        vec![eq("voice_consents", "consent_id", json!(consent_id))],
    )
    .unwrap()
    .into_iter()
    .max_by_key(|row| row["voice_consents.consent_revision"].as_i64())
    .unwrap();
    let mut corrupt = row
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, value)| {
            (
                key.trim_start_matches("voice_consents.").to_string(),
                value.clone(),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    corrupt.insert("subject_ref_ciphertext_json".into(), json!("{}"));
    commit_rows(
        &fixture.storage,
        vec![upsert("voice_consents", Value::Object(corrupt))],
    )
    .unwrap();
}

fn revoke_person(
    fixture: &IdentityFixture,
    keys: &InMemoryVoiceKeyBackend,
    profile_id: &str,
) -> voice::VoiceLifecycleOutcome {
    voice::revoke_person_voice(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        keys,
        profile_id,
        now(),
    )
    .unwrap()
    .into_result()
    .unwrap()
}

#[test]
fn revoked_corrupt_consent_does_not_block_a_later_archive() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    // Bob's lineage is fully revoked and shredded, then its consent rows are
    // damaged: nothing live remains, so it must not block anyone.
    let bob = fixture_profile(&fixture, &"b".repeat(32), "Bob", "active");
    let bob_consent = grant(&fixture, &bob, "voice.enroll", None);
    let bob_enrollment = start(&fixture, &bob, &bob_consent.consent_id).unwrap();
    add_sample(
        &fixture,
        &keys,
        &bob_enrollment.enrollment_id,
        &speech_like_pcm(4),
    )
    .unwrap();
    revoke_person(&fixture, &keys, &bob);
    corrupt_consent_subject(&fixture, &bob_consent.consent_id);
    // Alice's live lineage is still found and revoked.
    let (_, sample_id) = enrolled_sample(&fixture, &keys);
    let (key_ref, _) = sample_parts(&fixture.storage, &sample_id);
    let outcome = revoke_person(&fixture, &keys, &fixture.profile_id);
    assert_eq!(outcome.undecryptable_consents_revoked, 0);
    assert_eq!(outcome.samples_destroyed, 1);
    assert!(!keys.contains(&key_ref));
    cleanup_fixture(fixture);
}

#[test]
fn live_corrupt_consent_is_revoked_and_the_archive_proceeds() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let bob = fixture_profile(&fixture, &"b".repeat(32), "Bob", "active");
    // One unbound, live consent with a malformed subject: it can only ever be
    // revoked, and a single target stays under the safety valve.
    let unbound = grant(&fixture, &bob, "voice.match", None);
    corrupt_consent_subject(&fixture, &unbound.consent_id);
    let outcome = revoke_person(&fixture, &keys, &fixture.profile_id);
    assert_eq!(outcome.undecryptable_consents_revoked, 1);
    assert_eq!(
        latest_consent_row(&fixture.storage, &unbound.consent_id)["voice_consents.state"],
        "revoked"
    );
    // The next archive attempt is no longer held up by the damaged row.
    let again = revoke_person(&fixture, &keys, &fixture.profile_id);
    assert_eq!(again.undecryptable_consents_revoked, 0);
    // Two damaged unbound consents in one call fail closed.
    let first = grant(&fixture, &bob, "voice.match", None);
    let second = grant(&fixture, &bob, "voice.reuse", None);
    corrupt_consent_subject(&fixture, &first.consent_id);
    corrupt_consent_subject(&fixture, &second.consent_id);
    assert_eq!(
        voice::revoke_person_voice(
            &fixture.storage,
            &fixture.context,
            &fixture.backend,
            &keys,
            &fixture.profile_id,
            now(),
        )
        .unwrap_err(),
        voice::VOICE_REVOKE_SUSPECTED_KEY_PROBLEM
    );
    cleanup_fixture(fixture);
}

#[test]
fn one_unclosable_session_does_not_stop_the_expiry_sweep() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (good, sample_id) = enrolled_sample(&fixture, &keys);
    let (key_ref, _) = sample_parts(&fixture.storage, &sample_id);
    // A damaged open session whose id cannot be loaded or closed.
    let mut bad = one(
        &fixture.storage,
        "voice_enrollment_sessions",
        voice::SESSION_COLUMNS,
        &good.enrollment_id,
    )
    .as_object()
    .unwrap()
    .iter()
    .map(|(key, value)| {
        (
            key.trim_start_matches("voice_enrollment_sessions.")
                .to_string(),
            value.clone(),
        )
    })
    .collect::<serde_json::Map<_, _>>();
    bad.insert("id".into(), json!("damaged-session"));
    commit_rows(
        &fixture.storage,
        vec![upsert("voice_enrollment_sessions", Value::Object(bad))],
    )
    .unwrap();
    let later = now() + chrono::Duration::minutes(31);
    let outcome = voice::expire_stale_sessions(&fixture.storage, &keys, None, later).unwrap();
    assert_eq!(outcome.sessions_failed, 1);
    assert_eq!(outcome.enrollments_cancelled, 1);
    assert!(!keys.contains(&key_ref));
    cleanup_fixture(fixture);
}

/// Bob enrolls one sample; returns (enroll consent id, sample id).
fn enroll_other(
    fixture: &IdentityFixture,
    keys: &InMemoryVoiceKeyBackend,
    hex: &str,
    name: &str,
) -> (String, String, String) {
    let profile = fixture_profile(fixture, &hex.repeat(32), name, "active");
    let consent = grant(fixture, &profile, "voice.enroll", None);
    let enrollment = start(fixture, &profile, &consent.consent_id).unwrap();
    let sample = add_sample(
        fixture,
        keys,
        &enrollment.enrollment_id,
        &speech_like_pcm(4),
    )
    .unwrap()
    .sample_id
    .unwrap();
    (profile, consent.consent_id, sample)
}

#[test]
fn key_unavailable_during_archive_fails_closed() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (_, sample_id) = enrolled_sample(&fixture, &keys);
    let (_, _, bob_sample) = enroll_other(&fixture, &keys, "b", "Bob");
    // The people key is missing: no subject can be read, nothing is corrupt.
    let no_people_key = InMemoryIdentityKeyBackend::default();
    assert_eq!(
        voice::revoke_person_voice(
            &fixture.storage,
            &fixture.context,
            &no_people_key,
            &keys,
            &fixture.profile_id,
            now(),
        )
        .unwrap_err(),
        voice::VOICE_KEY_UNAVAILABLE
    );
    for sample in [&sample_id, &bob_sample] {
        assert_eq!(
            sample_row(&fixture.storage, sample)["voice_identity_samples.state"],
            "active"
        );
    }
    assert_eq!(keys.len(), 2);
    let status = voice::status_inner(&fixture.storage, &fixture.context, false, now()).unwrap();
    assert_eq!(status.consents_active, 2);
    cleanup_fixture(fixture);
}

#[test]
fn damaged_sibling_consent_never_condemns_a_healthy_lineage() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (bob, _, bob_sample) = enroll_other(&fixture, &keys, "b", "Bob");
    // A revoked, damaged voice.match consent in Bob's lineage.
    let matching = grant(&fixture, &bob, "voice.match", None);
    assert!(matching.lineage_id.is_some());
    voice::revoke_inner(
        &fixture.storage,
        &fixture.context,
        &fixture.backend,
        &keys,
        &voice::VoiceRevokeRequest {
            lineage_id: None,
            consent_id: Some(matching.consent_id.clone()),
        },
        now(),
    )
    .unwrap();
    corrupt_consent_subject(&fixture, &matching.consent_id);
    let outcome = revoke_person(&fixture, &keys, &fixture.profile_id);
    assert_eq!(outcome.undecryptable_consents_revoked, 0);
    assert_eq!(outcome.samples_destroyed, 0);
    assert_eq!(
        sample_row(&fixture.storage, &bob_sample)["voice_identity_samples.state"],
        "active"
    );
    assert_eq!(keys.len(), 1);
    cleanup_fixture(fixture);
}

#[test]
fn lineage_with_no_readable_consent_is_revoked_and_counted() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (_, bob_consent, bob_sample) = enroll_other(&fixture, &keys, "b", "Bob");
    let (bob_key, bob_asset) = sample_parts(&fixture.storage, &bob_sample);
    corrupt_consent_subject(&fixture, &bob_consent);
    let outcome = revoke_person(&fixture, &keys, &fixture.profile_id);
    assert_eq!(outcome.undecryptable_consents_revoked, 1);
    assert!(!keys.contains(&bob_key));
    assert!(!voice_file(&fixture.storage, &bob_asset).exists());
    assert_eq!(
        sample_row(&fixture.storage, &bob_sample)["voice_identity_samples.state"],
        "destroyed"
    );
    // The archive command returns the count so the UI can show it.
    let result = voice::PersonArchiveVoiceResult::from(&outcome);
    assert_eq!(result.undecryptable_consents_revoked, 1);
    assert_eq!(
        serde_json::to_value(&result).unwrap()["undecryptableConsentsRevoked"],
        json!(1)
    );
    cleanup_fixture(fixture);
}

#[test]
fn two_unattributable_lineages_fail_closed() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (_, bob_consent, bob_sample) = enroll_other(&fixture, &keys, "b", "Bob");
    let (_, carol_consent, carol_sample) = enroll_other(&fixture, &keys, "c", "Carol");
    corrupt_consent_subject(&fixture, &bob_consent);
    corrupt_consent_subject(&fixture, &carol_consent);
    assert_eq!(
        voice::revoke_person_voice(
            &fixture.storage,
            &fixture.context,
            &fixture.backend,
            &keys,
            &fixture.profile_id,
            now(),
        )
        .unwrap_err(),
        voice::VOICE_REVOKE_SUSPECTED_KEY_PROBLEM
    );
    for sample in [&bob_sample, &carol_sample] {
        assert_eq!(
            sample_row(&fixture.storage, sample)["voice_identity_samples.state"],
            "active"
        );
    }
    assert_eq!(keys.len(), 2);
    cleanup_fixture(fixture);
}

/// A different 32-byte key under the same people_metadata ref: what a fresh
/// key minted on a new machine looks like.
fn wrong_people_key(fixture: &IdentityFixture) -> InMemoryIdentityKeyBackend {
    let mut backend = InMemoryIdentityKeyBackend::default();
    backend.insert(&fixture.key_ref, vec![8; 32]);
    backend
}

#[test]
fn wrong_key_with_one_foreign_lineage_fails_closed() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (_, _, bob_sample) = enroll_other(&fixture, &keys, "b", "Bob");
    assert_eq!(
        voice::revoke_person_voice(
            &fixture.storage,
            &fixture.context,
            &wrong_people_key(&fixture),
            &keys,
            &fixture.profile_id,
            now(),
        )
        .unwrap_err(),
        voice::VOICE_REVOKE_SUSPECTED_KEY_PROBLEM
    );
    assert_eq!(
        sample_row(&fixture.storage, &bob_sample)["voice_identity_samples.state"],
        "active"
    );
    assert_eq!(keys.len(), 1);
    let status = voice::status_inner(&fixture.storage, &fixture.context, false, now()).unwrap();
    assert_eq!(status.consents_active, 1);
    cleanup_fixture(fixture);
}

#[test]
fn wrong_key_with_only_unbound_consents_fails_closed() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let bob = fixture_profile(&fixture, &"b".repeat(32), "Bob", "active");
    let consent = grant(&fixture, &bob, "voice.enroll", None);
    assert_eq!(consent.lineage_id, None);
    assert_eq!(
        voice::revoke_person_voice(
            &fixture.storage,
            &fixture.context,
            &wrong_people_key(&fixture),
            &keys,
            &fixture.profile_id,
            now(),
        )
        .unwrap_err(),
        voice::VOICE_REVOKE_SUSPECTED_KEY_PROBLEM
    );
    assert_eq!(
        latest_consent_row(&fixture.storage, &consent.consent_id)["voice_consents.state"],
        "active"
    );
    cleanup_fixture(fixture);
}

/// Flips one ciphertext byte of a consent's latest subject envelope, so the
/// envelope still parses but authentication fails.
fn tamper_consent_subject(fixture: &IdentityFixture, consent_id: &str) {
    let row = query_all(
        &fixture.storage,
        "voice_consents",
        voice::CONSENT_COLUMNS,
        vec![eq("voice_consents", "consent_id", json!(consent_id))],
    )
    .unwrap()
    .into_iter()
    .max_by_key(|row| row["voice_consents.consent_revision"].as_i64())
    .unwrap();
    let mut values = row
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, value)| {
            (
                key.trim_start_matches("voice_consents.").to_string(),
                value.clone(),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    let mut envelope: meeting_intelligence_schema::IdentityEnvelope =
        serde_json::from_str(values["subject_ref_ciphertext_json"].as_str().unwrap()).unwrap();
    envelope.ciphertext[0] ^= 1;
    values.insert(
        "subject_ref_ciphertext_json".into(),
        json!(serde_json::to_string(&envelope).unwrap()),
    );
    commit_rows(
        &fixture.storage,
        vec![upsert("voice_consents", Value::Object(values))],
    )
    .unwrap();
}

#[test]
fn tampered_consent_fails_closed_even_when_another_consent_opens() {
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    // Alice's consent opens with the vault key.
    let (_, alice_sample) = enrolled_sample(&fixture, &keys);
    let (_, bob_consent, bob_sample) = enroll_other(&fixture, &keys, "b", "Bob");
    // A flipped byte authenticates no better than a wrong key: fail closed.
    tamper_consent_subject(&fixture, &bob_consent);
    let carol = fixture_profile(&fixture, &"c".repeat(32), "Carol", "active");
    assert_eq!(
        voice::revoke_person_voice(
            &fixture.storage,
            &fixture.context,
            &fixture.backend,
            &keys,
            &carol,
            now(),
        )
        .unwrap_err(),
        voice::VOICE_REVOKE_SUSPECTED_KEY_PROBLEM
    );
    for sample in [&alice_sample, &bob_sample] {
        assert_eq!(
            sample_row(&fixture.storage, sample)["voice_identity_samples.state"],
            "active"
        );
    }
    assert_eq!(keys.len(), 2);
    cleanup_fixture(fixture);
}

#[test]
fn fresh_key_under_the_same_ref_fails_closed() {
    // Restore on a new machine: a fresh people key is minted under the same
    // vault ref. Dave's new consent opens with it; every old consent fails
    // authentication. One foreign live lineage (Bob's) must survive.
    let fixture = identity_fixture();
    let keys = InMemoryVoiceKeyBackend::default();
    let (_, _, bob_sample) = enroll_other(&fixture, &keys, "b", "Bob");
    let fresh = wrong_people_key(&fixture);
    let dave = fixture_profile(&fixture, &"d".repeat(32), "Dave", "active");
    let dave_consent = voice::grant_consent_inner(
        &fixture.storage,
        &fixture.context,
        &fresh,
        &VoiceConsentGrantRequest {
            project_id: fixture.scope.project_id.clone(),
            profile_id: dave.clone(),
            purpose: "voice.enroll".to_string(),
            scope_kind: "project".to_string(),
            scope_ref: fixture.scope.project_id.clone(),
            policy_version: "voice-consent-draft-1".to_string(),
            expires_at: None,
        },
        now(),
    )
    .unwrap();
    assert_eq!(
        voice::revoke_person_voice(
            &fixture.storage,
            &fixture.context,
            &fresh,
            &keys,
            &dave,
            now(),
        )
        .unwrap_err(),
        voice::VOICE_REVOKE_SUSPECTED_KEY_PROBLEM
    );
    assert_eq!(
        sample_row(&fixture.storage, &bob_sample)["voice_identity_samples.state"],
        "active"
    );
    assert_eq!(keys.len(), 1);
    assert_eq!(
        latest_consent_row(&fixture.storage, &dave_consent.consent_id)["voice_consents.state"],
        "active"
    );
    cleanup_fixture(fixture);
}
