---
version: "0.1.1b"
created_at: "2026-12-03"
last_update: "2026-12-03"
status: "beta"
superseded_by: null
attributes:
  domain: "speaker-identity"
  doc_type: "plan"
  scope: "People vault key creation: never mint a key under a ref that already has sealed rows; new error code PEOPLE_KEY_UNAVAILABLE"
  language: "Thai-first"
---

# People key: no silent re-mint

ปิด follow-up "ensure_key" จาก [Voice identity P3 plan](2026-12-03-voice-identity-p3-consent-and-custody.md) (limitations) บน branch `fix/people-key-no-silent-remint` จาก `origin/main` b238b5d

## Problem

Each People vault has one fixed key ref, `people_metadata:<vault-hex>`. `OsPeopleMetadataKeyBackend::ensure_key` minted a fresh key whenever the keyring entry was missing. After a restore on a new machine, or a lost keyring entry, profile creation silently replaced the key while rows sealed with the old key remained: every existing profile, link and roster entry became unreadable, and voice P3a then failed closed with `VOICE_REVOKE_SUSPECTED_KEY_PROBLEM`.

## Change

- New trait `PeopleKeyStore: IdentityKeyBackend` with `mint_key` (store a fresh key unless one exists). The OS backend implements it with the former `ensure_key` body; `ensure_key` is gone.
- `mint_key` on the OS backend holds the in-process mutex and the machine-wide `NativeKeyringProcessLock` (shared with knowledge keys, named `Global\FUNG-people-keyring-write-<sha256(key_ref)>`), so two app processes cannot both mint.
- `genesis_adapter::ensure_people_metadata_key(storage, vault_id, key_ref, store)` returns the stored key, mints only when `people_vault_has_sealed_rows` is false, and otherwise returns `PEOPLE_KEY_UNAVAILABLE`. Read errors fail closed.
- Rows checked (any row counts, whatever its status or null ciphertext):
  - by `vault_id`: `participant_profiles`, `speaker_identity_links`, `recording_participants`
  - by `key_ref`: `meeting_private_assets`
  - by `vault_id`: `voice_consents`, `voice_enrollment_sessions`, `voice_identity_samples`, `voice_identity_profiles`. Only Genesis's "unknown table" error (a ledger restored from before schema_v20) counts as no rows; any other read error fails closed. `voice_identity::table_present` is not used because it treats every error as absence.
  - Not checked: `identity_vaults.self_person_ref_ciphertext_json` (never written).
- `create_meeting_people_profile` (the only caller) now delegates to `create_meeting_people_profile_inner`, which takes the key store and a `before_commit` fence closure. The check runs before any asset file or row is written.
- TS: `PEOPLE_KEY_UNAVAILABLE` in `PEOPLE_ERROR_MESSAGES`, with a Thai message telling the user to restore the original key from the original machine or a backup.

## Error code

| Code | Where | Meaning | Recovery |
| --- | --- | --- | --- |
| `PEOPLE_KEY_UNAVAILABLE` | `meeting_people_profile_create` | The vault key is missing while rows sealed with it exist. Nothing was written. | Restore the original keyring entry from the original machine or a backup. |

`VOICE_KEY_UNAVAILABLE` was not reused: its message is about voice consent and archiving, not creating a person.

## Verification

Tests in `genesis_adapter.rs` (in-memory key store, never the OS keyring):

- `people_key_is_minted_for_a_vault_with_no_sealed_rows`
- `people_key_is_never_reminted_over_sealed_rows` (no key minted, no row or file written)
- `people_key_present_with_sealed_rows_creates_as_before`
- `people_key_read_error_mints_and_writes_nothing` (keyring read fails on an empty vault)
- `people_key_refused_when_only_private_assets_reference_it`
- `people_key_refused_when_only_voice_rows_exist`
- `people_sealed_row_check_knows_the_unknown_table_error`
- TS: `peopleErrorMessage("PEOPLE_KEY_UNAVAILABLE")` in `tests/meetingIntelligenceUi.test.mjs`

Results after merging origin/main 5f30ed7 (Windows, 2026-12-03; independent review: merge-ready, no blockers; targeted `people_`, meeting_knowledge, meeting_intelligence, genesis_adapter tests, clippy `-D warnings` and the UI contract test re-run on the merged tree):

| Check | Result |
| --- | --- |
| `cargo fmt --manifest-path src-tauri/Cargo.toml --all --check` | pass |
| `cargo clippy --manifest-path src-tauri/Cargo.toml --lib --all-targets -- -D warnings` | pass, no warnings |
| `cargo test --lib` (full run before the merge) | 1302 passed, 0 failed, 16 ignored; no playback flakes |
| `npx tsc --noEmit -p .` | pass |
| `npm run -s test:meeting-intelligence-contract` | 22 passed, 0 failed |
| `git diff --check` | clean |

These are source/CPU tests with in-memory key stores; the OS keyring path and the cross-process lock were not exercised.

## Limits

- Other People commands (update, archive, links, roster) already read the key with `get_key` and fail with "identity key is unavailable"; they never minted and are unchanged.
- The outer Tauri command path with the OS keyring is not exercised by tests.
- There is no in-app key restore; recovery is outside the app.
- Pre-existing, unchanged: on a vault with no sealed rows, creating a profile mints a key. Restoring a backup into that vault afterwards then fails closed with `KEY_REF_COLLISION` (`restore_key` refuses a different existing key), and the user must remove the new key before restoring.
- The cross-process lock is a no-op off Windows, as for knowledge keys.

## Version Diff

| Version | Change |
| --- | --- |
| 0.1.0b | First record: guarded People key minting and `PEOPLE_KEY_UNAVAILABLE`. |
| 0.1.1b | Review minors: cross-process mint lock, fail-closed voice-table read, three more tests, recorded results, restore-collision note. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0b | 2026-12-03 | beta | People key no-silent-re-mint fix recorded. | this PR | CLAUDE |
| 0.1.1b | 2026-12-03 | beta | Independent review minors fixed. | this PR | CLAUDE |
