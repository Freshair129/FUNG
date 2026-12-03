// These contracts are exercised by the native regression matrix before the
// production meeting workflow adopts the full schema surface.
#![allow(dead_code)]

use chacha20poly1305::{
    aead::{Aead, Payload},
    KeyInit, XChaCha20Poly1305, XNonce,
};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

const MAX_IDENTITY_ENVELOPE_CIPHERTEXT_BYTES: usize = 4096;

/// Versioned local contract shared by the LT, KE, MA, and SI-API lanes.
///
/// This module deliberately contains data contracts and fail-closed validation
/// only. Genesis transaction construction stays in `genesis_adapter` so later
/// consumers cannot bypass the single persistence boundary.
pub(crate) const CONTRACT_VERSION: i64 = 1;
pub(crate) const SCHEMA_VERSION: i64 = 12;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct MeetingScope {
    pub project_id: String,
    pub recording_id: String,
    pub meeting_session_id: String,
    pub source_session_id: String,
    pub track_id: String,
    pub source_generation: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SourceCoverageKind {
    Audio,
    Gap,
}

impl SourceCoverageKind {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            Self::Audio => "audio",
            Self::Gap => "gap",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct SourceCoverageInput {
    pub id: String,
    pub source_session_id: String,
    pub track_id: String,
    pub source_generation: i64,
    pub sequence_no: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub kind: SourceCoverageKind,
    pub audio_chunk_id: Option<String>,
    /// These are caller observations. The adapter replaces them with values
    /// read from the durable audio chunk and the file itself before commit.
    pub file_path: Option<String>,
    pub byte_size: Option<i64>,
    pub checksum: Option<String>,
    pub gap_reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TranscriptOrigin {
    LocalAsr,
    ProviderAsr,
    Human,
    Refinement,
}

impl TranscriptOrigin {
    pub(crate) fn as_str(&self) -> &'static str {
        match self {
            Self::LocalAsr => "local_asr",
            Self::ProviderAsr => "provider_asr",
            Self::Human => "human",
            Self::Refinement => "refinement",
        }
    }

    pub(crate) fn is_manual(&self) -> bool {
        matches!(self, Self::Human)
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub(crate) struct TranscriptRevisionInput {
    pub id: String,
    pub utterance_id: String,
    pub revision: i64,
    pub supersedes_revision: Option<i64>,
    pub expected_revision: Option<i64>,
    pub origin: TranscriptOrigin,
    pub raw_text: String,
    pub effective_text: String,
    pub language: Option<String>,
    pub confidence: Option<f64>,
    pub start_ms: i64,
    pub end_ms: i64,
    pub model_run_id: Option<String>,
    pub review_state: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct ParticipantAttribution {
    pub kind: String,
    pub participant_session_id: Option<String>,
    pub speaker_cluster_id: Option<String>,
    pub label_snapshot_ref: Option<String>,
    pub provider_ref_ciphertext: Option<PrivateIdentityReference>,
    pub identity_link_id: Option<String>,
    pub identity_expected_revision: Option<i64>,
    pub person_ref_ciphertext: Option<PrivateIdentityReference>,
    pub evidence_revision: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct KnowledgeEvidenceInput {
    pub id: String,
    pub collection_id: String,
    pub document_id: String,
    pub document_version_id: String,
    pub source_version: String,
    pub evidence_bundle_id: Option<String>,
    pub citation: Value,
    pub read_grant_id: Option<String>,
    pub share_grant_id: Option<String>,
    pub read_state: String,
    pub share_state: String,
    pub audience_policy_revision: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct MeetingAgentGrantContract {
    pub contract_version: i64,
    pub grant_id: String,
    pub meeting_session_id: String,
    pub mode: String,
    pub policy_version: String,
    pub expected_revision: i64,
    pub state: String,
    pub collection_ids: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct MeetingDeliveryContract {
    pub contract_version: i64,
    pub grant_id: Option<String>,
    pub evidence_bundle_id: Option<String>,
    pub destination_id: String,
    pub payload_hash: String,
    pub idempotency_key: String,
    pub audience_policy_revision: i64,
    pub state: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct ParticipantSourceEvidenceContract {
    pub contract_version: i64,
    pub participant_session_id: String,
    pub source_session_id: String,
    pub track_id: String,
    pub source_generation: i64,
    pub speaker_cluster_id: String,
    pub label_snapshot_ref: String,
    pub evidence_revision: i64,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub(crate) struct AtomicMeetingRequest {
    pub event_id: String,
    pub source_cursor: i64,
    pub committed_cursor: i64,
    pub scope: MeetingScope,
    pub sources: Vec<SourceCoverageInput>,
    pub revision: TranscriptRevisionInput,
    pub attribution: ParticipantAttribution,
    pub knowledge: Option<KnowledgeEvidenceInput>,
}

/// One durable, replay-safe unit of source processing. Input sequence numbers
/// advance once for the entire finalized chunk; transcript revisions are
/// append-only events inside that same Genesis transaction.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub(crate) struct MeetingIngestBatchRequest {
    pub operation_id: String,
    pub scope: MeetingScope,
    pub sources: Vec<SourceCoverageInput>,
    pub revisions: Vec<TranscriptRevisionInput>,
    pub revision_coverage: Vec<RevisionCoverageBinding>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct RevisionCoverageBinding {
    pub revision_id: String,
    pub coverage_ids: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct MeetingIngestBatchResult {
    pub contract_version: i64,
    pub operation_id: String,
    pub transaction_id: String,
    pub payload_hash: String,
    pub first_cursor: i64,
    pub last_cursor: i64,
    pub event_ids: Vec<String>,
    pub revision_ids: Vec<String>,
    pub idempotent: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct MeetingReplayCursor {
    pub recording_id: String,
    pub after_cursor: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingReplayPage {
    pub recording_id: String,
    pub high_watermark: i64,
    pub next_cursor: i64,
    pub has_more: bool,
    pub events: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub(crate) struct MeetingTranscriptSnapshot {
    pub recording_id: String,
    pub high_watermark: i64,
    pub utterances: Vec<Value>,
    pub legacy_snapshot: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub(crate) struct MeetingRevisionRequest {
    pub scope: MeetingScope,
    pub revision: TranscriptRevisionInput,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeCollectionSummary {
    pub collection_id: String,
    pub label: String,
    pub readable: bool,
    pub selected: bool,
    pub classification: String,
    pub revision: i64,
    pub document_count: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeSelectionCommand {
    pub project_id: String,
    pub recording_id: String,
    pub collection_ids: Vec<String>,
    pub expected_revision: i64,
    pub request_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeSelectionReceipt {
    pub revision: i64,
    pub selected_collection_ids: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeCollectionCreateRequest {
    pub project_id: Option<String>,
    pub classification: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeCollectionCreateResult {
    pub collection_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeSelectionRequest {
    pub project_id: String,
    pub recording_id: String,
    pub meeting_session_id: String,
    pub collection_ids: Vec<String>,
    pub meeting_date: Option<String>,
    pub timezone: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeImportResult {
    pub collection_id: String,
    pub document_id: String,
    pub version_id: String,
    pub chunk_count: u32,
    pub content_sha256: String,
    pub parser_version: String,
    pub warnings: Vec<String>,
    pub citation_locators: Vec<MeetingKnowledgeCitationLocator>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeCitationLocator {
    pub chunk_id: String,
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeMetricSaveRequest {
    pub request_id: String,
    pub project_id: String,
    pub recording_id: String,
    pub collection_ids: Vec<String>,
    pub document_version_id: String,
    pub chunk_id: String,
    pub metric_key: String,
    pub organization_ref: String,
    pub period_start: String,
    pub period_end: String,
    pub calendar: String,
    pub unit: String,
    pub currency: Option<String>,
    pub scale: String,
    pub basis: crate::meeting_knowledge::MetricBasis,
    pub value: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeMetricSaveResult {
    pub observation_id: String,
    pub basis: crate::meeting_knowledge::MetricBasis,
    pub value: crate::meeting_knowledge::Decimal,
    pub citation: crate::meeting_knowledge::EvidenceCitation,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeMetricComputeRequest {
    pub project_id: String,
    pub recording_id: String,
    pub collection_ids: Vec<String>,
    pub metric_key: String,
    pub organization_ref: String,
    pub period_start: String,
    pub period_end: String,
    pub calendar: String,
    pub unit: String,
    pub currency: Option<String>,
    pub scale: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeMetricComputeResult {
    pub metric_key: String,
    pub organization_ref: String,
    pub period_start: String,
    pub period_end: String,
    pub percentage: crate::meeting_knowledge::Decimal,
    pub citations: Vec<crate::meeting_knowledge::EvidenceCitation>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingKnowledgeSearchRequest {
    pub meeting_session_id: String,
    pub query: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingPeopleListRequest {
    pub scope: MeetingRecordingScope,
}

/// One recording of one project. People review, speaker→person links and the
/// attendee roster are recording-wide: the speaker a user sees in the
/// transcript (`transcript_segments.speaker_id`) spans every capture track,
/// and recordings imported from files have no per-track meeting scope at all.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct MeetingRecordingScope {
    pub project_id: String,
    pub recording_id: String,
}

impl MeetingRecordingScope {
    pub(crate) fn validate(&self) -> Result<(), String> {
        valid_id(&self.project_id, "project_id")?;
        valid_id(&self.recording_id, "recording_id")
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingPeopleProfileCreateRequest {
    pub project_id: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingPeopleProfileUpdateRequest {
    pub project_id: String,
    pub profile_id: String,
    pub expected_revision: i64,
    pub display_name: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingPeopleProfileArchiveRequest {
    pub profile_id: String,
    pub expected_revision: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingPeopleLinkProposalRequest {
    pub scope: MeetingRecordingScope,
    pub speaker_id: String,
    pub profile_id: String,
    pub expected_evidence_revision: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingPeopleLinkMutationRequest {
    pub scope: MeetingRecordingScope,
    pub link_id: String,
    pub expected_revision: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingPeopleProfile {
    pub profile_id: String,
    pub display_name: String,
    pub revision: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingPeopleSpeaker {
    pub speaker_id: String,
    pub display_label: String,
    pub evidence_revision: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingPeopleLink {
    pub link_id: String,
    pub speaker_id: String,
    pub profile_id: String,
    pub display_name: String,
    pub status: String,
    pub revision: i64,
    pub evidence_revision: i64,
    /// Stored before links were bound to recording speakers; never names
    /// anyone and is never decrypted.
    pub earlier_format: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingPeopleSnapshot {
    pub vault_id: String,
    pub profiles: Vec<MeetingPeopleProfile>,
    pub speakers: Vec<MeetingPeopleSpeaker>,
    pub links: Vec<MeetingPeopleLink>,
    /// Link rows left out because they could not be read as a link at all.
    pub skipped_link_count: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingRosterListRequest {
    pub scope: MeetingRecordingScope,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingRosterSetRequest {
    pub scope: MeetingRecordingScope,
    pub profile_ids: Vec<String>,
    pub expected_revision: i64,
}

/// The full attendee list of one recording. `revision` is 0 until a roster has
/// been saved; every change (including removals) advances it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingRosterSnapshot {
    pub vault_id: String,
    pub revision: i64,
    pub profile_ids: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentSelection {
    pub project_id: String,
    pub recording_id: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentMutationRequest {
    pub project_id: String,
    pub recording_id: String,
    pub request_id: String,
    pub expected_revision: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentStartRequest {
    pub project_id: String,
    pub recording_id: String,
    pub request_id: String,
    pub expected_revision: u64,
    pub mode: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentPolicyRequest {
    pub project_id: String,
    pub recording_id: String,
    pub request_id: String,
    pub expected_revision: u64,
    pub mode: String,
    pub allowed_topics: Vec<String>,
    pub expires_at: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentAskRequest {
    pub project_id: String,
    pub recording_id: String,
    pub request_id: String,
    pub expected_revision: u64,
    pub question: String,
    pub collection_ids: Vec<String>,
    pub transcript_cursor: i64,
    #[serde(default)]
    pub draft_kind: MeetingAgentDraftKind,
    #[serde(default)]
    pub model_name: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum MeetingAgentDraftKind {
    #[default]
    Extractive,
    ModelProposal,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentDeliveryPreviewRequest {
    pub project_id: String,
    pub recording_id: String,
    pub request_id: String,
    pub expected_revision: u64,
    pub draft_id: String,
    pub draft_revision: u64,
    pub scope: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentDeliveryApprovalRequest {
    pub project_id: String,
    pub recording_id: String,
    pub request_id: String,
    pub expected_revision: u64,
    pub intent_id: String,
    pub approved_payload_hash: String,
    pub scope: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentRevokeRequest {
    pub project_id: String,
    pub recording_id: String,
    pub request_id: String,
    pub expected_revision: u64,
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentCapability {
    pub readiness: String,
    pub reason_code: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentStatus {
    pub project_id: String,
    pub recording_id: String,
    pub revision: u64,
    pub last_observed_transcript_cursor: i64,
    pub mode: String,
    pub state: String,
    pub expires_at: Option<String>,
    pub blockers: Vec<String>,
    pub allowed_topics: Vec<String>,
    pub local_agent: MeetingAgentCapability,
    pub transcript_read: MeetingAgentCapability,
    pub knowledge_read: MeetingAgentCapability,
    pub automatic_trigger: MeetingAgentCapability,
    pub external_join: MeetingAgentCapability,
    pub external_media_read: MeetingAgentCapability,
    pub external_chat_send: MeetingAgentCapability,
    pub external_link_send: MeetingAgentCapability,
    pub external_file_upload: MeetingAgentCapability,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentPreflight {
    pub status: MeetingAgentStatus,
    pub collection_revision: i64,
    pub selected_collection_ids: Vec<String>,
    pub local_limits: MeetingAgentLocalLimits,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentLocalLimits {
    pub max_active_runs: u32,
    pub max_retrieval_attempts: u32,
    pub trigger_expiry_ms: u64,
    pub max_runs_per_minute: u32,
    pub max_runs_per_hour: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentCitation {
    pub document_id: String,
    pub version_id: String,
    pub locator: String,
    pub label: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentPrivateDraft {
    pub draft_id: String,
    pub revision: u64,
    pub text: String,
    pub citations: Vec<MeetingAgentCitation>,
    pub based_on_transcript_cursor: i64,
    pub expires_at: String,
    pub state: String,
    #[serde(default)]
    pub draft_kind: MeetingAgentDraftKind,
    #[serde(default)]
    pub model_run_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentDeliveryPreview {
    pub intent_id: String,
    pub payload_hash: String,
    pub destination_summary: String,
    pub state: String,
    pub approval_scope: String,
    pub external_dispatch_available: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingAgentHistoryEntry {
    pub id: String,
    pub kind: String,
    pub state: String,
    pub created_at: String,
    pub transcript_cursor: Option<i64>,
    pub evidence_count: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct MeetingCommitAttempt {
    pub transaction_id: String,
    pub expected_frontier: u64,
    pub committed_at: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct CommittedMeetingEvent {
    pub contract_version: i64,
    pub event_id: String,
    pub transaction_id: String,
    pub cursor: i64,
    pub revision_id: String,
    pub payload_hash: String,
    pub commit_sequence: Option<u64>,
    pub idempotent: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct PrivateIdentityReference {
    pub encrypted_blob_ref: String,
    pub ciphertext_sha256: String,
    pub envelope: IdentityEnvelope,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct IdentityEnvelope {
    pub version: u8,
    pub key_ref: String,
    pub nonce: Vec<u8>,
    pub aad_sha256: String,
    pub ciphertext: Vec<u8>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct IdentityAadContext {
    pub account_ref: Option<String>,
    pub scope: String,
    pub vault_id: String,
    pub entity_id: String,
    pub revision: i64,
    pub model_context: String,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(crate) struct PersonIdentityPayload {
    pub link_id: String,
    pub profile_id: String,
    pub person_id: String,
    pub display_name: String,
    pub account_ref: Option<String>,
    pub vault_id: String,
    pub relationship_revision: i64,
    pub profile_revision: i64,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PersonProfilePayload {
    pub profile_id: String,
    pub person_id: String,
    pub display_name: String,
    pub vault_id: String,
    pub revision: i64,
}

impl Zeroize for PersonProfilePayload {
    fn zeroize(&mut self) {
        self.profile_id.zeroize();
        self.person_id.zeroize();
        self.display_name.zeroize();
        self.vault_id.zeroize();
        self.revision.zeroize();
    }
}

impl Drop for PersonProfilePayload {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl PersonProfilePayload {
    fn validate(&self) -> Result<(), String> {
        valid_id(&self.profile_id, "opaque profile id")?;
        if !self.profile_id.starts_with("profile:") {
            return Err("identity profile id must be an opaque native reference".to_string());
        }
        valid_id(&self.person_id, "decrypted person id")?;
        valid_id(&self.display_name, "decrypted person display name")?;
        valid_id(&self.vault_id, "identity vault id")?;
        if self.revision < 1 {
            return Err("identity profile revision must be positive".to_string());
        }
        Ok(())
    }
}

impl Zeroize for PersonIdentityPayload {
    fn zeroize(&mut self) {
        self.link_id.zeroize();
        self.profile_id.zeroize();
        self.person_id.zeroize();
        self.display_name.zeroize();
        self.account_ref.zeroize();
        self.vault_id.zeroize();
        self.relationship_revision.zeroize();
        self.profile_revision.zeroize();
    }
}

#[derive(PartialEq, Eq)]
pub(crate) struct AuthorizedPerson {
    pub person_id: String,
    pub display_name: String,
    pub link_id: String,
    pub profile_id: String,
    pub profile_revision: i64,
}

impl std::fmt::Debug for AuthorizedPerson {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AuthorizedPerson")
            .field("redacted", &true)
            .finish()
    }
}

impl Drop for AuthorizedPerson {
    fn drop(&mut self) {
        self.person_id.zeroize();
        self.display_name.zeroize();
        self.link_id.zeroize();
        self.profile_id.zeroize();
        self.profile_revision.zeroize();
    }
}

pub(crate) trait IdentityKeyBackend {
    fn get_key(&self, key_ref: &str) -> Result<Option<Vec<u8>>, String>;
}

/// A People metadata key store that can also create a vault's key.
///
/// `mint_key` alone never decides whether minting is safe: a vault's key ref
/// is fixed, so a key minted while rows sealed under the old key still exist
/// would leave them unreadable for good. Callers go through
/// `genesis_adapter::ensure_people_metadata_key`, which refuses that case.
pub(crate) trait PeopleKeyStore: IdentityKeyBackend {
    /// Stores a fresh random key under `key_ref` unless one already exists,
    /// and returns the stored key.
    fn mint_key(&self, key_ref: &str) -> Result<Vec<u8>, String>;
}

pub(crate) struct OsPeopleMetadataKeyBackend;

impl PeopleKeyStore for OsPeopleMetadataKeyBackend {
    fn mint_key(&self, key_ref: &str) -> Result<Vec<u8>, String> {
        use std::sync::Mutex;
        static KEY_CREATION: Mutex<()> = Mutex::new(());

        validate_key_ref(key_ref)?;
        let suffix = key_ref
            .strip_prefix("people_metadata:")
            .ok_or_else(|| "identity key namespace is invalid".to_string())?;
        let account = format!("people_metadata::{suffix}");
        let entry = keyring::Entry::new("FUNG", &account)
            .map_err(|_| "identity keyring unavailable".to_string())?;
        let _guard = KEY_CREATION
            .lock()
            .map_err(|_| "identity keyring unavailable".to_string())?;
        // A second app process on the same keyring must not mint its own key
        // between this read and the write below.
        let process_guard = crate::meeting_knowledge::NativeKeyringProcessLock::acquire(&format!(
            "Global\\FUNG-people-keyring-write-{}",
            sha256_hex(key_ref.as_bytes())
        ))
        .map_err(|_| "identity keyring unavailable".to_string())?;
        match entry.get_secret() {
            Ok(secret) => return Ok(secret),
            Err(keyring::Error::NoEntry) => {}
            Err(_) => return Err("identity keyring unavailable".to_string()),
        }
        let mut key = Zeroizing::new([0u8; 32]);
        OsRng.fill_bytes(&mut *key);
        entry
            .set_secret(&*key)
            .map_err(|_| "identity keyring unavailable".to_string())?;
        let read_back = Zeroizing::new(
            entry
                .get_secret()
                .map_err(|_| "identity keyring unavailable".to_string())?,
        );
        if read_back.as_slice() != &key[..] {
            return Err("identity keyring verification failed".to_string());
        }
        process_guard
            .release()
            .map_err(|_| "identity keyring unavailable".to_string())?;
        Ok(read_back.to_vec())
    }
}

impl OsPeopleMetadataKeyBackend {
    /// Restores a key only after the caller has verified the owner recovery
    /// flow. Existing values are accepted only when they match byte-for-byte.
    pub(crate) fn restore_key(&self, key_ref: &str, recovered: &[u8]) -> Result<(), String> {
        use std::sync::Mutex;
        static KEY_RESTORE: Mutex<()> = Mutex::new(());

        validate_key_ref(key_ref)?;
        if recovered.len() != 32 {
            return Err("identity key has invalid length".to_string());
        }
        let suffix = key_ref
            .strip_prefix("people_metadata:")
            .ok_or_else(|| "identity key namespace is invalid".to_string())?;
        let account = format!("people_metadata::{suffix}");
        let entry = keyring::Entry::new("FUNG", &account)
            .map_err(|_| "identity keyring unavailable".to_string())?;
        let _guard = KEY_RESTORE
            .lock()
            .map_err(|_| "identity keyring unavailable".to_string())?;
        match entry.get_secret() {
            Ok(existing) if existing.as_slice() == recovered => return Ok(()),
            Ok(existing) => {
                let _existing = Zeroizing::new(existing);
                return Err("KEY_REF_COLLISION".to_string());
            }
            Err(keyring::Error::NoEntry) => {}
            Err(_) => return Err("identity keyring unavailable".to_string()),
        }
        entry
            .set_secret(recovered)
            .map_err(|_| "identity keyring unavailable".to_string())?;
        let read_back = Zeroizing::new(
            entry
                .get_secret()
                .map_err(|_| "identity keyring unavailable".to_string())?,
        );
        if read_back.as_slice() != recovered {
            return Err("identity keyring verification failed".to_string());
        }
        Ok(())
    }
}

impl IdentityKeyBackend for OsPeopleMetadataKeyBackend {
    fn get_key(&self, key_ref: &str) -> Result<Option<Vec<u8>>, String> {
        validate_key_ref(key_ref)?;
        let suffix = key_ref
            .strip_prefix("people_metadata:")
            .ok_or_else(|| "identity key namespace is invalid".to_string())?;
        let account = format!("people_metadata::{suffix}");
        let entry = keyring::Entry::new("FUNG", &account)
            .map_err(|_| "identity keyring unavailable".to_string())?;
        match entry.get_secret() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("identity keyring unavailable".to_string()),
        }
    }
}

pub(crate) fn seal_person_profile(
    payload: &PersonProfilePayload,
    context: &IdentityAadContext,
    key_ref: &str,
    backend: &dyn IdentityKeyBackend,
) -> Result<PrivateIdentityReference, String> {
    validate_key_ref(key_ref)?;
    payload.validate()?;
    if context.revision != payload.revision
        || context.entity_id != payload.profile_id
        || context.vault_id != payload.vault_id
        || context.model_context != "people_profile"
    {
        return Err("identity profile AAD scope mismatch".to_string());
    }
    let key = backend
        .get_key(key_ref)?
        .ok_or_else(|| "identity key is unavailable".to_string())?;
    let key = Zeroizing::new(key);
    if key.len() != 32 {
        return Err("identity key has invalid length".to_string());
    }
    let cipher = XChaCha20Poly1305::new_from_slice(&key)
        .map_err(|_| "identity cipher initialization failed".to_string())?;
    let aad =
        serde_json::to_vec(context).map_err(|_| "identity AAD serialization failed".to_string())?;
    let plaintext = Zeroizing::new(
        serde_json::to_vec(payload)
            .map_err(|_| "identity profile serialization failed".to_string())?,
    );
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut nonce);
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plaintext.as_slice(),
                aad: &aad,
            },
        )
        .map_err(|_| "identity profile encryption failed".to_string())?;
    let reference = PrivateIdentityReference {
        encrypted_blob_ref: format!("identity-envelope:{}", Uuid::new_v4().simple()),
        ciphertext_sha256: sha256_hex(&ciphertext),
        envelope: IdentityEnvelope {
            version: 1,
            key_ref: key_ref.to_string(),
            nonce: nonce.to_vec(),
            aad_sha256: sha256_hex(&aad),
            ciphertext,
        },
    };
    validate_private_identity_reference(&reference)?;
    Ok(reference)
}

pub(crate) fn open_person_profile(
    reference: &PrivateIdentityReference,
    context: &IdentityAadContext,
    expected_profile_id: &str,
    expected_revision: i64,
    backend: &dyn IdentityKeyBackend,
) -> Result<PersonProfilePayload, String> {
    let key = backend
        .get_key(&reference.envelope.key_ref)?
        .ok_or_else(|| "identity key is unavailable".to_string())?;
    let key = Zeroizing::new(key);
    open_person_profile_with_key(
        reference,
        context,
        expected_profile_id,
        expected_revision,
        &key,
    )
}

pub(crate) fn open_person_profile_with_key(
    reference: &PrivateIdentityReference,
    context: &IdentityAadContext,
    expected_profile_id: &str,
    expected_revision: i64,
    key: &[u8],
) -> Result<PersonProfilePayload, String> {
    validate_private_identity_reference(reference)?;
    let expected_key_ref = Uuid::parse_str(&context.vault_id)
        .map(|vault| format!("people_metadata:{}", vault.simple()))
        .unwrap_or_else(|_| format!("people_metadata:{}", context.vault_id));
    if context.revision != expected_revision
        || context.entity_id != expected_profile_id
        || context.model_context != "people_profile"
        || reference.envelope.key_ref != expected_key_ref
    {
        return Err("identity profile AAD context mismatch".to_string());
    }
    if key.len() != 32 {
        return Err("identity key has invalid length".to_string());
    }
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| "identity cipher initialization failed".to_string())?;
    let aad =
        serde_json::to_vec(context).map_err(|_| "identity AAD serialization failed".to_string())?;
    if sha256_hex(&aad) != reference.envelope.aad_sha256 {
        return Err("identity AAD context mismatch".to_string());
    }
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(
                XNonce::from_slice(&reference.envelope.nonce),
                Payload {
                    msg: &reference.envelope.ciphertext,
                    aad: &aad,
                },
            )
            .map_err(|_| "identity profile authentication failed".to_string())?,
    );
    let mut payload: PersonProfilePayload = serde_json::from_slice(&plaintext)
        .map_err(|_| "identity profile payload is malformed".to_string())?;
    payload.validate()?;
    if payload.profile_id != expected_profile_id
        || payload.revision != expected_revision
        || payload.vault_id != context.vault_id
    {
        payload.zeroize();
        return Err("identity profile semantic scope mismatch".to_string());
    }
    Ok(payload)
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct InMemoryIdentityKeyBackend {
    keys: std::collections::BTreeMap<String, Vec<u8>>,
}

#[cfg(test)]
impl InMemoryIdentityKeyBackend {
    pub(crate) fn insert(&mut self, key_ref: &str, key: Vec<u8>) {
        self.keys.insert(key_ref.to_string(), key);
    }
}

#[cfg(test)]
impl Drop for InMemoryIdentityKeyBackend {
    fn drop(&mut self) {
        for key in self.keys.values_mut() {
            key.zeroize();
        }
    }
}

#[cfg(test)]
impl IdentityKeyBackend for InMemoryIdentityKeyBackend {
    fn get_key(&self, key_ref: &str) -> Result<Option<Vec<u8>>, String> {
        validate_key_ref(key_ref)?;
        Ok(self.keys.get(key_ref).cloned())
    }
}

/// In-memory `PeopleKeyStore` for tests: never touches the OS keyring and
/// counts how many keys it minted.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct InMemoryPeopleKeyStore {
    keys: std::cell::RefCell<std::collections::BTreeMap<String, Zeroizing<Vec<u8>>>>,
    minted: std::cell::Cell<usize>,
}

#[cfg(test)]
impl InMemoryPeopleKeyStore {
    pub(crate) fn with_key(key_ref: &str, key: Vec<u8>) -> Self {
        let store = Self::default();
        store
            .keys
            .borrow_mut()
            .insert(key_ref.to_string(), Zeroizing::new(key));
        store
    }

    pub(crate) fn minted(&self) -> usize {
        self.minted.get()
    }
}

#[cfg(test)]
impl IdentityKeyBackend for InMemoryPeopleKeyStore {
    fn get_key(&self, key_ref: &str) -> Result<Option<Vec<u8>>, String> {
        validate_key_ref(key_ref)?;
        Ok(self
            .keys
            .borrow()
            .get(key_ref)
            .map(|key| key.as_slice().to_vec()))
    }
}

#[cfg(test)]
impl PeopleKeyStore for InMemoryPeopleKeyStore {
    fn mint_key(&self, key_ref: &str) -> Result<Vec<u8>, String> {
        validate_key_ref(key_ref)?;
        let mut keys = self.keys.borrow_mut();
        if let Some(existing) = keys.get(key_ref) {
            return Ok(existing.as_slice().to_vec());
        }
        let mut key = Zeroizing::new(vec![0u8; 32]);
        OsRng.fill_bytes(&mut key);
        let minted = key.as_slice().to_vec();
        keys.insert(key_ref.to_string(), key);
        self.minted.set(self.minted.get() + 1);
        Ok(minted)
    }
}

fn valid_id(value: &str, field: &str) -> Result<(), String> {
    if value.is_empty() || value.len() > 256 || value.chars().any(char::is_control) {
        return Err(format!("invalid {field}"));
    }
    Ok(())
}

fn valid_sha256(value: &str, field: &str) -> Result<(), String> {
    if value.len() != 64 || !value.chars().all(|character| character.is_ascii_hexdigit()) {
        return Err(format!("invalid {field}"));
    }
    Ok(())
}

impl MeetingScope {
    pub(crate) fn validate(&self) -> Result<(), String> {
        valid_id(&self.project_id, "project_id")?;
        valid_id(&self.recording_id, "recording_id")?;
        valid_id(&self.meeting_session_id, "meeting_session_id")?;
        valid_id(&self.source_session_id, "source_session_id")?;
        valid_id(&self.track_id, "track_id")?;
        if self.source_generation < 1 {
            return Err("source_generation must start at 1".to_string());
        }
        Ok(())
    }
}

impl SourceCoverageInput {
    pub(crate) fn validate(&self, scope: &MeetingScope) -> Result<(), String> {
        valid_id(&self.id, "source coverage id")?;
        valid_id(&self.source_session_id, "source_session_id")?;
        valid_id(&self.track_id, "track_id")?;
        if self.source_session_id != scope.source_session_id
            || self.track_id != scope.track_id
            || self.source_generation != scope.source_generation
        {
            return Err("source coverage scope/generation mismatch".to_string());
        }
        if self.sequence_no < 0 || self.start_ms < 0 || self.end_ms <= self.start_ms {
            return Err("source coverage range is invalid".to_string());
        }
        match self.kind {
            SourceCoverageKind::Audio => {
                valid_id(
                    self.audio_chunk_id
                        .as_deref()
                        .ok_or_else(|| "audio coverage needs audio_chunk_id".to_string())?,
                    "audio_chunk_id",
                )?;
                if let Some(path) = &self.file_path {
                    if path.trim().is_empty() || path.contains("://") || path.starts_with("\\\\") {
                        return Err("audio coverage path must be a local path".to_string());
                    }
                }
                if let Some(byte_size) = self.byte_size {
                    if byte_size <= 0 {
                        return Err("audio coverage byte_size must be positive".to_string());
                    }
                }
                if let Some(checksum) = &self.checksum {
                    valid_sha256(checksum, "audio coverage checksum")?;
                }
                if self.gap_reason.is_some() {
                    return Err("audio coverage cannot carry gap_reason".to_string());
                }
            }
            SourceCoverageKind::Gap => {
                if self.audio_chunk_id.is_some()
                    || self.file_path.is_some()
                    || self.byte_size.is_some()
                    || self.checksum.is_some()
                {
                    return Err("gap coverage cannot carry audio custody fields".to_string());
                }
                let reason = self
                    .gap_reason
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                    .ok_or_else(|| "gap coverage needs a non-empty reason".to_string())?;
                if reason.eq_ignore_ascii_case("silence")
                    || reason.to_ascii_lowercase().contains("silence")
                {
                    return Err("a source gap cannot be labelled silence".to_string());
                }
            }
        }
        Ok(())
    }
}

impl ParticipantAttribution {
    pub(crate) fn validate(&self) -> Result<(), String> {
        valid_id(&self.kind, "attribution kind")?;
        if self.participant_session_id.is_none() && self.speaker_cluster_id.is_none() {
            return Err(
                "attribution needs participant_session_id or speaker_cluster_id".to_string(),
            );
        }
        if self.evidence_revision < 0 {
            return Err("attribution evidence_revision must be non-negative".to_string());
        }
        for (value, field) in [
            (
                self.participant_session_id.as_deref(),
                "participant_session_id",
            ),
            (self.speaker_cluster_id.as_deref(), "speaker_cluster_id"),
            (self.label_snapshot_ref.as_deref(), "label_snapshot_ref"),
        ] {
            if let Some(value) = value {
                valid_id(value, field)?;
            }
        }
        if let Some(reference) = &self.provider_ref_ciphertext {
            validate_private_identity_reference(reference)?;
        }
        if let Some(reference) = &self.person_ref_ciphertext {
            validate_private_identity_reference(reference)?;
        }
        if let Some(link_id) = &self.identity_link_id {
            valid_id(link_id, "identity_link_id")?;
            if !link_id.starts_with("identity-link:") {
                return Err("identity_link_id must be an opaque native reference".to_string());
            }
            if self.kind != "confirmed_person" {
                return Err(
                    "only confirmed_person attribution may carry an identity link".to_string(),
                );
            }
            if self.identity_expected_revision.is_none() {
                return Err("identity link requires expected review revision".to_string());
            }
        } else if self.identity_expected_revision.is_some() || self.person_ref_ciphertext.is_some()
        {
            return Err("identity review fields require an identity link".to_string());
        }
        if self.kind == "confirmed_person" && self.identity_link_id.is_none() {
            return Err(
                "confirmed_person attribution requires a reviewed identity link".to_string(),
            );
        }
        Ok(())
    }
}

impl KnowledgeEvidenceInput {
    pub(crate) fn validate(&self) -> Result<(), String> {
        valid_id(&self.id, "knowledge evidence id")?;
        valid_id(&self.collection_id, "knowledge collection id")?;
        valid_id(&self.document_id, "knowledge document id")?;
        valid_id(&self.document_version_id, "knowledge document version id")?;
        valid_id(&self.source_version, "knowledge source version")?;
        if self
            .evidence_bundle_id
            .as_deref()
            .is_some_and(|value| valid_id(value, "evidence bundle id").is_err())
        {
            return Err("invalid evidence bundle id".to_string());
        }
        valid_id(&self.read_state, "read_state")?;
        valid_id(&self.share_state, "share_state")?;
        if self.read_state == "granted" && self.read_grant_id.is_none() {
            return Err("read grant state needs read_grant_id".to_string());
        }
        if self.share_state == "granted" {
            if self.read_state != "granted"
                || self.share_grant_id.is_none()
                || self.audience_policy_revision.is_none()
            {
                return Err("sharing requires an explicit readable audience grant".to_string());
            }
        } else if self.share_grant_id.is_some() {
            return Err("share_grant_id is not valid without granted share_state".to_string());
        }
        if self
            .audience_policy_revision
            .is_some_and(|revision| revision < 0)
        {
            return Err("audience_policy_revision must be non-negative".to_string());
        }
        reject_sensitive_json_keys(&self.citation, "knowledge citation")?;
        Ok(())
    }
}

impl AtomicMeetingRequest {
    pub(crate) fn validate(&self) -> Result<(), String> {
        valid_id(&self.event_id, "event_id")?;
        self.scope.validate()?;
        if self.source_cursor < 0 || self.committed_cursor < 0 || self.sources.is_empty() {
            return Err("source/event cursors or coverage are invalid".to_string());
        }
        for source in &self.sources {
            source.validate(&self.scope)?;
        }
        let mut sequences = self
            .sources
            .iter()
            .map(|source| source.sequence_no)
            .collect::<Vec<_>>();
        sequences.sort_unstable();
        if sequences
            .windows(2)
            .any(|window| window[1] != window[0].saturating_add(1))
            || sequences.last().copied() != Some(self.source_cursor)
        {
            return Err(
                "source coverage sequence and source cursor are not contiguous".to_string(),
            );
        }
        for pair in self.sources.iter().enumerate() {
            for other in self.sources.iter().skip(pair.0 + 1) {
                if pair.1.track_id == other.track_id
                    && pair.1.source_generation == other.source_generation
                    && pair.1.start_ms < other.end_ms
                    && other.start_ms < pair.1.end_ms
                {
                    return Err("source coverage ranges overlap".to_string());
                }
            }
        }

        let revision = &self.revision;
        valid_id(&revision.id, "transcript revision id")?;
        valid_id(&revision.utterance_id, "utterance_id")?;
        if revision.revision < 1
            || revision.start_ms < 0
            || revision.end_ms <= revision.start_ms
            || revision.raw_text.is_empty()
            || revision.effective_text.is_empty()
        {
            return Err("transcript revision fields or range are invalid".to_string());
        }
        if revision
            .confidence
            .is_some_and(|confidence| !(0.0..=1.0).contains(&confidence))
        {
            return Err("confidence must be nullable or between 0 and 1".to_string());
        }
        if revision.expected_revision.is_some_and(|value| value < 0)
            || revision.supersedes_revision.is_some_and(|value| value < 1)
        {
            return Err("revision expectations must be non-negative".to_string());
        }
        if revision
            .model_run_id
            .as_deref()
            .is_some_and(|value| value.is_empty())
        {
            return Err("model_run_id cannot be empty".to_string());
        }
        if revision.review_state != "unreviewed" && revision.review_state != "reviewed" {
            return Err("review_state must be unreviewed or reviewed".to_string());
        }
        if revision.start_ms
            < self
                .sources
                .iter()
                .map(|source| source.start_ms)
                .min()
                .unwrap_or(0)
            || revision.end_ms
                > self
                    .sources
                    .iter()
                    .map(|source| source.end_ms)
                    .max()
                    .unwrap_or(0)
        {
            return Err("transcript revision is outside supplied source coverage".to_string());
        }
        self.attribution.validate()?;
        if let Some(knowledge) = &self.knowledge {
            knowledge.validate()?;
        }
        Ok(())
    }
}

impl MeetingIngestBatchRequest {
    pub(crate) fn validate(&self) -> Result<(), String> {
        valid_id(&self.operation_id, "operation_id")?;
        self.scope.validate()?;
        if self.sources.is_empty() || self.sources.len() > 64 || self.revisions.len() > 64 {
            return Err("meeting input batch exceeds bounded source/revision limits".to_string());
        }
        for source in &self.sources {
            source.validate(&self.scope)?;
        }
        let mut sequences = self
            .sources
            .iter()
            .map(|source| source.sequence_no)
            .collect::<Vec<_>>();
        sequences.sort_unstable();
        if sequences
            .windows(2)
            .any(|pair| pair[1] != pair[0].saturating_add(1))
        {
            return Err("meeting input batch source sequences are not contiguous".to_string());
        }
        for (index, source) in self.sources.iter().enumerate() {
            if self
                .sources
                .iter()
                .skip(index + 1)
                .any(|other| source.start_ms < other.end_ms && other.start_ms < source.end_ms)
            {
                return Err("meeting input batch source ranges overlap".to_string());
            }
        }
        let mut utterance_ids = std::collections::HashSet::new();
        let mut revision_ids = std::collections::HashSet::new();
        for revision in &self.revisions {
            valid_id(&revision.id, "transcript revision id")?;
            valid_id(&revision.utterance_id, "utterance_id")?;
            if !utterance_ids.insert(&revision.utterance_id) || !revision_ids.insert(&revision.id) {
                return Err(
                    "meeting input batch repeats an utterance or revision identity".to_string(),
                );
            }
            if revision.revision < 1
                || revision.start_ms < 0
                || revision.end_ms <= revision.start_ms
                || revision.raw_text.trim().is_empty()
                || revision.effective_text.trim().is_empty()
                || revision.raw_text.len() > 12_000
                || revision.effective_text.len() > 12_000
                || revision
                    .confidence
                    .is_some_and(|value| !(0.0..=1.0).contains(&value))
                || revision.review_state != "unreviewed"
                || revision.origin != TranscriptOrigin::LocalAsr
            {
                return Err(
                    "input batch revisions must be bounded, unreviewed ASR output".to_string(),
                );
            }
        }
        let mut bound_revisions = std::collections::HashSet::new();
        for binding in &self.revision_coverage {
            valid_id(&binding.revision_id, "coverage binding revision id")?;
            if binding.coverage_ids.is_empty()
                || binding.coverage_ids.len() > 64
                || !bound_revisions.insert(&binding.revision_id)
            {
                return Err(
                    "revision coverage binding is empty, duplicated, or too large".to_string(),
                );
            }
            let mut seen_coverage = std::collections::HashSet::new();
            for coverage_id in &binding.coverage_ids {
                valid_id(coverage_id, "revision coverage id")?;
                if !seen_coverage.insert(coverage_id) {
                    return Err("revision coverage binding repeats a source ID".to_string());
                }
            }
        }
        if bound_revisions.len() != self.revisions.len()
            || self
                .revisions
                .iter()
                .any(|revision| !bound_revisions.contains(&revision.id))
            || self.revision_coverage.iter().any(|binding| {
                self.revisions
                    .iter()
                    .all(|revision| revision.id != binding.revision_id)
            })
        {
            return Err(
                "each transcript revision must bind exact durable source coverage".to_string(),
            );
        }
        let encoded = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        if encoded.len() > 1_048_576 {
            return Err("meeting input batch payload exceeds 1 MiB".to_string());
        }
        Ok(())
    }
}

pub(crate) fn audio_range_is_covered(spans: &[(i64, i64)], start_ms: i64, end_ms: i64) -> bool {
    if start_ms < 0 || end_ms <= start_ms {
        return false;
    }
    let mut sorted = spans.to_vec();
    sorted.sort_unstable_by_key(|span| span.0);
    let mut cursor = start_ms;
    for (start, end) in sorted {
        if end <= cursor {
            continue;
        }
        if start > cursor {
            return false;
        }
        cursor = cursor.max(end);
        if cursor >= end_ms {
            return true;
        }
    }
    false
}

pub(crate) fn canonical_sha256<T: Serialize + ?Sized>(value: &T) -> Result<String, String> {
    let encoded = serde_json::to_vec(value).map_err(|error| error.to_string())?;
    Ok(format!("{:x}", Sha256::digest(encoded)))
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn validate_key_ref(value: &str) -> Result<(), String> {
    let Some(suffix) = value.strip_prefix("people_metadata:") else {
        return Err("identity key must use the people_metadata namespace".to_string());
    };
    if suffix.len() != 32
        || !suffix
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        return Err("identity key reference must be opaque".to_string());
    }
    Ok(())
}

fn validate_blob_ref(value: &str) -> Result<(), String> {
    let Some(suffix) = value.strip_prefix("identity-envelope:") else {
        return Err("private identity data needs an opaque envelope reference".to_string());
    };
    if suffix.len() != 32
        || !suffix
            .chars()
            .all(|character| character.is_ascii_hexdigit())
    {
        return Err("private identity data needs an opaque envelope reference".to_string());
    }
    Ok(())
}

impl PersonIdentityPayload {
    fn validate(&self) -> Result<(), String> {
        valid_id(&self.link_id, "identity link id")?;
        valid_id(&self.profile_id, "opaque profile id")?;
        if !self.profile_id.starts_with("profile:") {
            return Err("identity profile id must be an opaque native reference".to_string());
        }
        valid_id(&self.person_id, "decrypted person id")?;
        valid_id(&self.display_name, "decrypted person display name")?;
        if let Some(account_ref) = self.account_ref.as_deref() {
            valid_id(account_ref, "identity account ref")?;
        }
        valid_id(&self.vault_id, "identity vault id")?;
        if self.relationship_revision < 1 || self.profile_revision < 1 {
            return Err("identity relationship revisions must be positive".to_string());
        }
        Ok(())
    }
}

pub(crate) fn seal_person_identity(
    payload: &PersonIdentityPayload,
    context: &IdentityAadContext,
    key_ref: &str,
    backend: &dyn IdentityKeyBackend,
) -> Result<PrivateIdentityReference, String> {
    validate_key_ref(key_ref)?;
    payload.validate()?;
    if context.revision < 1 {
        return Err("identity AAD revision must be positive".to_string());
    }
    let key = backend
        .get_key(key_ref)?
        .ok_or_else(|| "identity key is unavailable".to_string())?;
    let key = Zeroizing::new(key);
    if key.len() != 32 {
        return Err("identity key has invalid length".to_string());
    }
    let cipher = XChaCha20Poly1305::new_from_slice(&key)
        .map_err(|_| "identity cipher initialization failed".to_string())?;
    let aad =
        serde_json::to_vec(context).map_err(|_| "identity AAD serialization failed".to_string())?;
    let plaintext = Zeroizing::new(
        serde_json::to_vec(payload)
            .map_err(|_| "identity payload serialization failed".to_string())?,
    );
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut nonce);
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plaintext.as_slice(),
                aad: &aad,
            },
        )
        .map_err(|_| "identity encryption failed".to_string())?;
    let reference = PrivateIdentityReference {
        encrypted_blob_ref: format!("identity-envelope:{}", Uuid::new_v4().simple()),
        ciphertext_sha256: sha256_hex(&ciphertext),
        envelope: IdentityEnvelope {
            version: 1,
            key_ref: key_ref.to_string(),
            nonce: nonce.to_vec(),
            aad_sha256: sha256_hex(&aad),
            ciphertext,
        },
    };
    validate_private_identity_reference(&reference)?;
    Ok(reference)
}

pub(crate) fn open_person_identity(
    reference: &PrivateIdentityReference,
    context: &IdentityAadContext,
    expected_link_id: &str,
    expected_revision: i64,
    backend: &dyn IdentityKeyBackend,
) -> Result<AuthorizedPerson, String> {
    validate_private_identity_reference(reference)?;
    if context.revision != expected_revision {
        return Err("identity AAD revision does not match review revision".to_string());
    }
    let key = backend
        .get_key(&reference.envelope.key_ref)?
        .ok_or_else(|| "identity key is unavailable".to_string())?;
    let key = Zeroizing::new(key);
    if key.len() != 32 {
        return Err("identity key has invalid length".to_string());
    }
    let cipher = XChaCha20Poly1305::new_from_slice(&key)
        .map_err(|_| "identity cipher initialization failed".to_string())?;
    let aad =
        serde_json::to_vec(context).map_err(|_| "identity AAD serialization failed".to_string())?;
    if sha256_hex(&aad) != reference.envelope.aad_sha256 {
        return Err("identity AAD context mismatch".to_string());
    }
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(
                XNonce::from_slice(&reference.envelope.nonce),
                Payload {
                    msg: &reference.envelope.ciphertext,
                    aad: &aad,
                },
            )
            .map_err(|_| "identity authentication failed".to_string())?,
    );
    let payload = Zeroizing::new(
        serde_json::from_slice::<PersonIdentityPayload>(&plaintext)
            .map_err(|_| "identity payload decode failed".to_string())?,
    );
    payload.validate()?;
    if payload.link_id != expected_link_id
        || payload.account_ref != context.account_ref
        || payload.vault_id != context.vault_id
        || payload.relationship_revision != expected_revision
    {
        return Err("identity semantic relationship mismatch".to_string());
    }
    Ok(AuthorizedPerson {
        person_id: payload.person_id.clone(),
        display_name: payload.display_name.clone(),
        link_id: payload.link_id.clone(),
        profile_id: payload.profile_id.clone(),
        profile_revision: payload.profile_revision,
    })
}

pub(crate) fn validate_private_identity_reference(
    reference: &PrivateIdentityReference,
) -> Result<(), String> {
    validate_blob_ref(&reference.encrypted_blob_ref)?;
    valid_sha256(&reference.ciphertext_sha256, "ciphertext_sha256")?;
    if reference.envelope.version != 1
        || reference.envelope.nonce.len() != 24
        || reference.envelope.ciphertext.len() < 16
    {
        return Err("identity envelope is malformed".to_string());
    }
    if reference.envelope.ciphertext.len() > MAX_IDENTITY_ENVELOPE_CIPHERTEXT_BYTES {
        return Err("identity envelope exceeds the bounded payload limit".to_string());
    }
    validate_key_ref(&reference.envelope.key_ref)?;
    valid_sha256(&reference.envelope.aad_sha256, "identity aad digest")?;
    if sha256_hex(&reference.envelope.ciphertext) != reference.ciphertext_sha256 {
        return Err("identity ciphertext digest mismatch".to_string());
    }
    Ok(())
}

fn reject_sensitive_json_keys(value: &Value, field: &str) -> Result<(), String> {
    match value {
        Value::Object(object) => {
            for (key, child) in object {
                let normalized = key.to_ascii_lowercase();
                if [
                    "secret",
                    "token",
                    "password",
                    "private_key",
                    "biometric",
                    "embedding",
                    "voiceprint",
                ]
                .iter()
                .any(|forbidden| normalized.contains(forbidden))
                {
                    return Err(format!("{field} contains protected field {key}"));
                }
                reject_sensitive_json_keys(child, field)?;
            }
        }
        Value::Array(values) => {
            for child in values {
                reject_sensitive_json_keys(child, field)?;
            }
        }
        _ => {}
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Voice identity (contract voice-identity-v1, custody section).
//
// Voice biometric keys live in their own `voice_biometric` namespace, apart
// from `people_metadata`: one key per committed template revision and one per
// dedicated enrollment sample, so shredding a key destroys exactly that data.
// The envelope is the same IdentityEnvelope v1 / XChaCha20-Poly1305 with an
// IdentityAadContext as additional data.
// ---------------------------------------------------------------------------

/// Which voice object a `voice_biometric` key protects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum VoiceKeyTarget {
    /// `t<profile_revision>`: one committed template revision.
    Template(i64),
    /// `s<sample-hex>`: one dedicated enrollment sample.
    Sample,
}

fn is_opaque_hex(value: &str) -> bool {
    value.len() == 32
        && value
            .chars()
            .all(|character| character.is_ascii_digit() || ('a'..='f').contains(&character))
}

/// Accepts only `voice_biometric:<vault-hex>:<lineage-hex>:t<revision>` and
/// `voice_biometric:<vault-hex>:<lineage-hex>:s<sample-hex>`. The people key
/// validator stays untouched so neither namespace can stand in for the other.
pub(crate) fn validate_voice_key_ref(value: &str) -> Result<VoiceKeyTarget, String> {
    let invalid = || "VOICE_KEY_REF_INVALID".to_string();
    let suffix = value.strip_prefix("voice_biometric:").ok_or_else(invalid)?;
    let mut parts = suffix.split(':');
    let (Some(vault), Some(lineage), Some(object), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(invalid());
    };
    if !is_opaque_hex(vault) || !is_opaque_hex(lineage) {
        return Err(invalid());
    }
    if let Some(revision) = object.strip_prefix('t') {
        if revision.is_empty()
            || revision.len() > 9
            || revision.starts_with('0')
            || !revision.chars().all(|character| character.is_ascii_digit())
        {
            return Err(invalid());
        }
        let revision = revision.parse::<i64>().map_err(|_| invalid())?;
        return Ok(VoiceKeyTarget::Template(revision));
    }
    if let Some(sample) = object.strip_prefix('s') {
        if is_opaque_hex(sample) {
            return Ok(VoiceKeyTarget::Sample);
        }
    }
    Err(invalid())
}

/// `voice_biometric:<vault-hex>:<lineage-hex>:s<sample-hex>`.
pub(crate) fn voice_sample_key_ref(
    vault_id: &str,
    lineage_id: &str,
    sample_id: &str,
) -> Result<String, String> {
    let vault = Uuid::parse_str(vault_id).map_err(|_| "VOICE_KEY_REF_INVALID".to_string())?;
    let key_ref = format!(
        "voice_biometric:{}:{lineage_id}:s{sample_id}",
        vault.simple()
    );
    validate_voice_key_ref(&key_ref)?;
    Ok(key_ref)
}

/// `voice_biometric:<vault-hex>:<lineage-hex>:t<profile_revision>`.
pub(crate) fn voice_template_key_ref(
    vault_id: &str,
    lineage_id: &str,
    profile_revision: i64,
) -> Result<String, String> {
    let vault = Uuid::parse_str(vault_id).map_err(|_| "VOICE_KEY_REF_INVALID".to_string())?;
    let key_ref = format!(
        "voice_biometric:{}:{lineage_id}:t{profile_revision}",
        vault.simple()
    );
    validate_voice_key_ref(&key_ref)?;
    Ok(key_ref)
}

/// Create, load and delete per-object voice keys.
pub(crate) trait VoiceKeyBackend {
    /// Creates a fresh random key. An entry that already exists is never
    /// reused: the call fails with `VOICE_KEY_REF_COLLISION`.
    fn create_key(&self, key_ref: &str) -> Result<Zeroizing<Vec<u8>>, String>;
    fn get_key(&self, key_ref: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String>;
    /// Deletes the entry. A missing entry counts as deleted.
    fn delete_key(&self, key_ref: &str) -> Result<(), String>;
}

/// The OS keyring backend: service `FUNG`, account
/// `voice_biometric::<vault-hex>:<lineage-hex>:<object>`.
pub(crate) struct OsVoiceBiometricKeyBackend;

impl OsVoiceBiometricKeyBackend {
    fn entry(key_ref: &str) -> Result<keyring::Entry, String> {
        validate_voice_key_ref(key_ref)?;
        let suffix = key_ref
            .strip_prefix("voice_biometric:")
            .ok_or_else(|| "VOICE_KEY_REF_INVALID".to_string())?;
        keyring::Entry::new("FUNG", &format!("voice_biometric::{suffix}"))
            .map_err(|_| "VOICE_KEYRING_UNAVAILABLE".to_string())
    }
}

impl VoiceKeyBackend for OsVoiceBiometricKeyBackend {
    fn create_key(&self, key_ref: &str) -> Result<Zeroizing<Vec<u8>>, String> {
        use std::sync::Mutex;
        static KEY_CREATION: Mutex<()> = Mutex::new(());

        let entry = Self::entry(key_ref)?;
        let _guard = KEY_CREATION
            .lock()
            .map_err(|_| "VOICE_KEYRING_UNAVAILABLE".to_string())?;
        match entry.get_secret() {
            Ok(existing) => {
                drop(Zeroizing::new(existing));
                return Err("VOICE_KEY_REF_COLLISION".to_string());
            }
            Err(keyring::Error::NoEntry) => {}
            Err(_) => return Err("VOICE_KEYRING_UNAVAILABLE".to_string()),
        }
        let mut key = Zeroizing::new(vec![0u8; 32]);
        OsRng.fill_bytes(&mut key);
        entry
            .set_secret(&key)
            .map_err(|_| "VOICE_KEYRING_UNAVAILABLE".to_string())?;
        let read_back = Zeroizing::new(
            entry
                .get_secret()
                .map_err(|_| "VOICE_KEYRING_UNAVAILABLE".to_string())?,
        );
        if read_back.as_slice() != key.as_slice() {
            return Err("VOICE_KEYRING_VERIFICATION_FAILED".to_string());
        }
        Ok(key)
    }

    fn get_key(&self, key_ref: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        match Self::entry(key_ref)?.get_secret() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("VOICE_KEYRING_UNAVAILABLE".to_string()),
        }
    }

    fn delete_key(&self, key_ref: &str) -> Result<(), String> {
        match Self::entry(key_ref)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("VOICE_KEY_DESTROY_FAILED".to_string()),
        }
    }
}

/// Test double for [`VoiceKeyBackend`], mirroring `InMemoryIdentityKeyBackend`.
/// `fail_deletes` simulates a keyring that refuses to delete.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct InMemoryVoiceKeyBackend {
    keys: std::sync::Mutex<std::collections::BTreeMap<String, Zeroizing<Vec<u8>>>>,
    pub(crate) fail_deletes: std::sync::atomic::AtomicBool,
}

#[cfg(test)]
impl InMemoryVoiceKeyBackend {
    pub(crate) fn contains(&self, key_ref: &str) -> bool {
        self.keys.lock().unwrap().contains_key(key_ref)
    }

    pub(crate) fn insert(&self, key_ref: &str, key: Vec<u8>) {
        self.keys
            .lock()
            .unwrap()
            .insert(key_ref.to_string(), Zeroizing::new(key));
    }

    pub(crate) fn len(&self) -> usize {
        self.keys.lock().unwrap().len()
    }
}

#[cfg(test)]
impl VoiceKeyBackend for InMemoryVoiceKeyBackend {
    fn create_key(&self, key_ref: &str) -> Result<Zeroizing<Vec<u8>>, String> {
        validate_voice_key_ref(key_ref)?;
        let mut keys = self.keys.lock().unwrap();
        if keys.contains_key(key_ref) {
            return Err("VOICE_KEY_REF_COLLISION".to_string());
        }
        let mut key = Zeroizing::new(vec![0u8; 32]);
        OsRng.fill_bytes(&mut key);
        keys.insert(key_ref.to_string(), key.clone());
        Ok(key)
    }

    fn get_key(&self, key_ref: &str) -> Result<Option<Zeroizing<Vec<u8>>>, String> {
        validate_voice_key_ref(key_ref)?;
        Ok(self.keys.lock().unwrap().get(key_ref).cloned())
    }

    fn delete_key(&self, key_ref: &str) -> Result<(), String> {
        validate_voice_key_ref(key_ref)?;
        if self.fail_deletes.load(std::sync::atomic::Ordering::SeqCst) {
            return Err("VOICE_KEY_DESTROY_FAILED".to_string());
        }
        self.keys.lock().unwrap().remove(key_ref);
        Ok(())
    }
}

fn seal_envelope_with_key(
    plaintext: &[u8],
    context: &IdentityAadContext,
    key_ref: &str,
    key: &[u8],
) -> Result<IdentityEnvelope, String> {
    if key.len() != 32 {
        return Err("identity key has invalid length".to_string());
    }
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| "identity cipher initialization failed".to_string())?;
    let aad =
        serde_json::to_vec(context).map_err(|_| "identity AAD serialization failed".to_string())?;
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut nonce);
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| "identity encryption failed".to_string())?;
    Ok(IdentityEnvelope {
        version: 1,
        key_ref: key_ref.to_string(),
        nonce: nonce.to_vec(),
        aad_sha256: sha256_hex(&aad),
        ciphertext,
    })
}

fn open_envelope_with_key(
    envelope: &IdentityEnvelope,
    context: &IdentityAadContext,
    key: &[u8],
) -> Result<Zeroizing<Vec<u8>>, String> {
    if envelope.version != 1 || envelope.nonce.len() != 24 || envelope.ciphertext.len() < 16 {
        return Err("identity envelope is malformed".to_string());
    }
    if key.len() != 32 {
        return Err("identity key has invalid length".to_string());
    }
    let cipher = XChaCha20Poly1305::new_from_slice(key)
        .map_err(|_| "identity cipher initialization failed".to_string())?;
    let aad =
        serde_json::to_vec(context).map_err(|_| "identity AAD serialization failed".to_string())?;
    if sha256_hex(&aad) != envelope.aad_sha256 {
        return Err("identity AAD context mismatch".to_string());
    }
    cipher
        .decrypt(
            XNonce::from_slice(&envelope.nonce),
            Payload {
                msg: &envelope.ciphertext,
                aad: &aad,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| "identity authentication failed".to_string())
}

/// Seals small voice metadata (person, subject, actor and source refs) under
/// the vault's `people_metadata` key. These are identity metadata, not
/// biometric data, so they share the vault key with the People directory.
pub(crate) fn seal_voice_metadata(
    plaintext: &[u8],
    context: &IdentityAadContext,
    key_ref: &str,
    backend: &dyn IdentityKeyBackend,
) -> Result<IdentityEnvelope, String> {
    validate_key_ref(key_ref)?;
    if !context.model_context.starts_with("voice_metadata::") {
        return Err("voice metadata AAD context is invalid".to_string());
    }
    let key = Zeroizing::new(
        backend
            .get_key(key_ref)?
            .ok_or_else(|| "identity key is unavailable".to_string())?,
    );
    seal_envelope_with_key(plaintext, context, key_ref, &key)
}

pub(crate) fn open_voice_metadata(
    envelope: &IdentityEnvelope,
    context: &IdentityAadContext,
    backend: &dyn IdentityKeyBackend,
) -> Result<Zeroizing<Vec<u8>>, String> {
    validate_key_ref(&envelope.key_ref)?;
    let key = Zeroizing::new(
        backend
            .get_key(&envelope.key_ref)?
            .ok_or_else(|| "identity key is unavailable".to_string())?,
    );
    open_envelope_with_key(envelope, context, &key)
}

/// Seals voice biometric data (sample PCM, template material) under its own
/// `voice_biometric` key. The AAD context names the scope (`voice_sample` or
/// `voice_template`) and a `voice_biometric::` model context.
pub(crate) fn seal_voice_biometric(
    plaintext: &[u8],
    context: &IdentityAadContext,
    key_ref: &str,
    key: &[u8],
) -> Result<IdentityEnvelope, String> {
    validate_voice_key_ref(key_ref)?;
    if !matches!(context.scope.as_str(), "voice_sample" | "voice_template")
        || !context.model_context.starts_with("voice_biometric::")
    {
        return Err("voice biometric AAD context is invalid".to_string());
    }
    seal_envelope_with_key(plaintext, context, key_ref, key)
}

pub(crate) fn open_voice_biometric(
    envelope: &IdentityEnvelope,
    context: &IdentityAadContext,
    key: &[u8],
) -> Result<Zeroizing<Vec<u8>>, String> {
    validate_voice_key_ref(&envelope.key_ref)?;
    if !matches!(context.scope.as_str(), "voice_sample" | "voice_template") {
        return Err("voice biometric AAD context is invalid".to_string());
    }
    open_envelope_with_key(envelope, context, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_agent_ask_defaults_to_extractive() {
        let request: MeetingAgentAskRequest = serde_json::from_value(serde_json::json!({
            "projectId": "p", "recordingId": "r", "requestId": "ask-1",
            "expectedRevision": 1, "question": "what", "collectionIds": ["c"],
            "transcriptCursor": 4
        }))
        .unwrap();
        assert_eq!(request.draft_kind, MeetingAgentDraftKind::Extractive);
        assert_eq!(request.model_name, None);
        let old_draft: MeetingAgentPrivateDraft = serde_json::from_value(serde_json::json!({
            "draftId": "draft-a", "revision": 1, "text": "old answer", "citations": [],
            "basedOnTranscriptCursor": 4, "expiresAt": "2026-09-25T00:00:00Z", "state": "private"
        }))
        .unwrap();
        assert_eq!(old_draft.draft_kind, MeetingAgentDraftKind::Extractive);
        assert_eq!(old_draft.model_run_id, None);
    }

    #[test]
    fn repeated_text_is_not_an_identity_key() {
        let first = TranscriptRevisionInput {
            id: "revision-a".to_string(),
            utterance_id: "utterance-a".to_string(),
            revision: 1,
            supersedes_revision: None,
            expected_revision: None,
            origin: TranscriptOrigin::LocalAsr,
            raw_text: "same words".to_string(),
            effective_text: "same words".to_string(),
            language: None,
            confidence: None,
            start_ms: 0,
            end_ms: 100,
            model_run_id: None,
            review_state: "unreviewed".to_string(),
        };
        let mut second = first.clone();
        second.id = "revision-b".to_string();
        second.utterance_id = "utterance-b".to_string();
        assert_ne!(
            canonical_sha256(&first).unwrap(),
            canonical_sha256(&second).unwrap()
        );
    }

    #[test]
    fn gap_and_identity_boundaries_are_fail_closed() {
        let scope = MeetingScope {
            project_id: "p".to_string(),
            recording_id: "r".to_string(),
            meeting_session_id: "m".to_string(),
            source_session_id: "s".to_string(),
            track_id: "t".to_string(),
            source_generation: 1,
        };
        let gap = SourceCoverageInput {
            id: "gap".to_string(),
            source_session_id: "s".to_string(),
            track_id: "t".to_string(),
            source_generation: 1,
            sequence_no: 0,
            start_ms: 0,
            end_ms: 100,
            kind: SourceCoverageKind::Gap,
            audio_chunk_id: None,
            file_path: None,
            byte_size: None,
            checksum: None,
            gap_reason: Some("silence".to_string()),
        };
        assert!(gap.validate(&scope).is_err());
        let identity = ParticipantAttribution {
            kind: "confirmed_person".to_string(),
            participant_session_id: Some("participant-session".to_string()),
            speaker_cluster_id: None,
            label_snapshot_ref: Some("label-snapshot".to_string()),
            provider_ref_ciphertext: None,
            identity_link_id: Some("link".to_string()),
            identity_expected_revision: Some(1),
            person_ref_ciphertext: None,
            evidence_revision: 1,
        };
        assert!(identity.validate().is_err());
    }

    #[test]
    fn oversized_identity_envelope_fails_closed_before_decrypt() {
        let ciphertext = vec![0u8; MAX_IDENTITY_ENVELOPE_CIPHERTEXT_BYTES + 1];
        let reference = PrivateIdentityReference {
            encrypted_blob_ref: "identity-envelope:11111111111111111111111111111111".to_string(),
            ciphertext_sha256: sha256_hex(&ciphertext),
            envelope: IdentityEnvelope {
                version: 1,
                key_ref: "people_metadata:22222222222222222222222222222222".to_string(),
                nonce: vec![0; 24],
                aad_sha256: "3".repeat(64),
                ciphertext,
            },
        };
        let backend = InMemoryIdentityKeyBackend::default();
        let context = IdentityAadContext {
            account_ref: Some("account".to_string()),
            scope: "scope".to_string(),
            vault_id: "vault".to_string(),
            entity_id: "identity-link:11111111111111111111111111111111".to_string(),
            revision: 1,
            model_context: "none".to_string(),
        };
        let error = open_person_identity(
            &reference,
            &context,
            "identity-link:11111111111111111111111111111111",
            1,
            &backend,
        )
        .unwrap_err();
        assert!(error.contains("bounded payload limit"));
    }

    #[test]
    fn recovered_people_key_can_verify_profile_before_keyring_restore() {
        let vault_id = "00000000-0000-0000-0000-000000000001";
        let key_ref = format!(
            "people_metadata:{}",
            Uuid::parse_str(vault_id).unwrap().simple()
        );
        let key = Zeroizing::new([7u8; 32]);
        let mut backend = InMemoryIdentityKeyBackend::default();
        backend.insert(&key_ref, key.to_vec());
        let context = IdentityAadContext {
            account_ref: Some("account:local".to_string()),
            scope: "local_owner_vault:00000000-0000-0000-0000-000000000001".to_string(),
            vault_id: vault_id.to_string(),
            entity_id: "profile:123".to_string(),
            revision: 1,
            model_context: "people_profile".to_string(),
        };
        let profile = PersonProfilePayload {
            profile_id: "profile:123".to_string(),
            person_id: "person:123".to_string(),
            display_name: "Alice".to_string(),
            vault_id: vault_id.to_string(),
            revision: 1,
        };
        let reference = seal_person_profile(&profile, &context, &key_ref, &backend).unwrap();
        let opened =
            open_person_profile_with_key(&reference, &context, "profile:123", 1, &key[..]).unwrap();
        assert!(opened == profile);

        let wrong_key = [8u8; 32];
        assert!(
            open_person_profile_with_key(&reference, &context, "profile:123", 1, &wrong_key,)
                .is_err()
        );
    }
}
