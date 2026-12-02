import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (relativePath) =>
  fs.readFileSync(path.join(root, relativePath), "utf8");

const contract = read("contracts/voice-identity-v1.yaml");
const adapter = read("src-tauri/src/genesis_adapter.rs");
const jobs = read("src-tauri/src/job_engine.rs");
const design = read("docs/specs/2026-09-21-speaker-identity-domain-design.md");
const fixtureDir = "tests/fixtures/voice-identity";

test("voice identity contract records owner decisions and approval boundary", () => {
  for (const marker of [
    "OD-01 per-meeting roster",
    "OD-02 encrypted enrollment audio retained",
    "OD-03 consented internal Thai corpus",
    "owner-approved 2026-12-01 for P0 only",
    "consent_wording: \"NOT APPROVED",
    "default: off",
  ]) {
    assert.ok(contract.includes(marker), `contract is missing: ${marker}`);
  }
  assert.ok(design.includes("OD-02"), "design must record owner decision OD-02");
});

test("voice identity schema is the next add-only Genesis version", () => {
  const head = Number(contract.match(/previous_version: (\d+)/)[1]);
  const next = Number(contract.match(/schema_version: (\d+)/)[1]);
  assert.equal(next, head + 1);
  assert.match(adapter, new RegExp(`fn schema_v${head}\\(`));
  // If another feature claims the next version first, this contract must be renumbered.
  if (new RegExp(`fn schema_v${next}\\(`).test(adapter)) {
    assert.match(adapter, /voice_identity_profiles/, `schema_v${next} exists but does not carry voice tables`);
  }
  for (const table of [
    "voice_consents",
    "voice_enrollment_sessions",
    "voice_identity_samples",
    "voice_identity_profiles",
  ]) {
    assert.ok(contract.includes(`${table}:`), `missing table ${table}`);
  }
});

test("voice identity reuses the existing People foundation instead of duplicating it", () => {
  for (const table of [
    "identity_vaults",
    "participant_profiles",
    "recording_participants",
    "speaker_identity_links",
  ]) {
    assert.match(adapter, new RegExp(`"${table}"`), `source no longer has ${table}`);
    assert.ok(contract.includes(`${table}:`), `contract must name reused table ${table}`);
  }
  assert.ok(!/^\s+participant_profiles:\n\s+columns:/m.test(contract), "must not redefine participant_profiles");
});

test("biometric custody is separate from people metadata and never backed up", () => {
  for (const marker of [
    "voice_biometric:<vault-hex>:<lineage-hex>:t<profile_revision>",
    "voice_biometric:<vault-hex>:<lineage-hex>:s<sample-hex>",
    "destroy_pending",
    "restore never moves a profile out of revoked",
    "restored_suspended=true",
    "match_enabled is reset to false",
    "separate from people_metadata:<vault-hex>",
    "delete_credential",
    "is_reparse",
    "voice_biometric keys and voice_enrollment_sample / voice_template assets are excluded",
    "no voice key is ever restored",
    "suspended(needs_reenrollment)",
  ]) {
    assert.ok(contract.includes(marker), `contract is missing: ${marker}`);
  }
});

test("new job kinds do not change legacy first-input semantics", () => {
  assert.match(jobs, /SpeakerDiarize/);
  for (const kind of ["voice.identity.enroll", "speakers.identify"]) {
    assert.ok(contract.includes(`${kind}:`), `missing job kind ${kind}`);
  }
  assert.ok(contract.includes('voice.identity.enroll: ["enrollment:<session-id>"]'));
  assert.ok(contract.includes("input_refs[1] stays reserved for transcription-mode"));
  assert.match(jobs, /TranscriptionMode::parse\(mode_ref\)/, "slot-1 rule no longer matches job_engine.rs");
  assert.ok(contract.includes("requires_recording: false"));
  assert.ok(contract.includes("no_calibration"));
});

test("gallery entry is bound to consent for the same profile lineage", () => {
  for (const marker of [
    "subject_profile_lineage_id equals the profile lineage",
    "active voice.reuse consent for the same lineage",
    "mutation_guard:",
    "never creates a row for a speaker that already has",
    "must accept voice_match",
  ]) {
    assert.ok(contract.includes(marker), `contract is missing: ${marker}`);
  }
  assert.match(adapter, /!= "manual_review"/, "voice_match code-change note no longer matches source");
});

test("worker fixtures match the declared embedding contract", () => {
  const request = JSON.parse(read(`${fixtureDir}/embedding-request.json`));
  const response = JSON.parse(read(`${fixtureDir}/embedding-response.json`));
  assert.equal(request.version, 1);
  assert.equal(response.version, 1);
  assert.equal(request.preprocessingId, response.preprocessingId);
  assert.deepEqual(request.model, response.model);
  const spanIds = new Set(request.spans.map((span) => span.spanId));
  assert.deepEqual(request.audioFormat, { encoding: "pcm_s16le", sampleRate: 16000, channels: 1 });
  for (const span of request.spans) {
    assert.ok(!("audioPath" in span), "worker must never receive an audio file path");
    assert.ok(Number.isInteger(span.byteLength) && span.byteLength % 2 === 0);
  }
  for (const item of response.embeddings) {
    assert.ok(spanIds.has(item.spanId), `unknown span ${item.spanId}`);
    if (item.vector === null) {
      assert.match(contract, new RegExp(item.error));
    } else {
      assert.equal(item.vector.length, response.dimension);
    }
  }
});
