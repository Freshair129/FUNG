//! The job engine: one durable queue, one worker, and one place where a row
//! in `jobs` becomes work that actually runs.
//!
//! Before this module a job row was a claim, not a promise. `create_job`
//! wrote `status: "queued"` and nothing ever read it back, while the three
//! operations that *did* run real work — post-meeting summarisation, the
//! knowledge-graph build, and the transcript catch-up pass — each spawned
//! their own detached thread and hand-wrote their own job rows. Four
//! different notions of "a job" with no queue, no retry, no cancellation, and
//! no survival across a restart.
//!
//! The design decisions worth knowing:
//!
//! * **One worker, serialised.** Every kind the engine runs contends for the
//!   same scarce local resources — the Ollama endpoint, the whisper worker,
//!   and the single-writer Genesis WAL. Running two at once would not
//!   finish either sooner, and would make progress reporting a lie. Adding
//!   parallelism later is a change to [`Schedule`] and the worker loop, not
//!   to the handlers.
//! * **Handlers must be idempotent.** Retry is only safe if a second attempt
//!   converges on the same result rather than appending a second one. Every
//!   kind registered here satisfies that; see [`JobKind`] for how each does.
//!   A kind that cannot be made idempotent must not be registered.
//! * **`queued` is durable.** The queue lives in the ledger, not in memory.
//!   The in-memory [`Schedule`] is a cache of it, rebuilt at startup by
//!   [`JobEngine::adopt_pending`], so closing FUNG with work outstanding
//!   resumes rather than discards.
//! * **Cancellation is honest.** A job that has not started is cancelled
//!   immediately. A job already inside a handler is *not* interrupted — the
//!   handlers block in a 600-second HTTP call or a whisper subprocess with no
//!   cancellation point — so the request is recorded and applied when the
//!   handler returns. [`CancelOutcome`] says which of the two happened rather
//!   than reporting both as success.

use std::collections::HashSet;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tauri::{Emitter, Manager};
use uuid::Uuid;

use crate::{genesis_adapter, now};

/// Attempts a job gets before the engine stops trying, counting the first
/// run. Three is one immediate try plus two chances for a transient
/// condition (Ollama restarting, whisper busy) to clear.
pub(crate) const MAX_ATTEMPTS: i64 = 3;

/// Delay before the second attempt; doubles for each attempt after it.
const BASE_BACKOFF: Duration = Duration::from_secs(15);

/// Ceiling on the backoff. Past this the delay stops being "wait for the
/// blip to pass" and starts being "the user has gone home", at which point
/// the failing job should be visible rather than pending.
const MAX_BACKOFF: Duration = Duration::from_secs(300);

/// How long the worker parks when the queue is empty. It is woken by the
/// condvar on every enqueue, so this is only a backstop against a missed
/// notification, not the normal wake path.
const IDLE_PARK: Duration = Duration::from_secs(60);

/// The engine's single-read page size (paging past it exists via
/// `genesis_adapter::query_all`). One page of pending jobs is far more than
/// a queue one person drives ever holds, so the single read stays.
const GENESIS_QUERY_LIMIT: u32 = crate::genesis_adapter::ROW_CAP;

/// The `jobs.status` values that mean "this job is not finished".
///
/// Shared with [`crate::recovery`], which must leave these alone for kinds
/// the engine can run: terminalising a `queued` row at startup is exactly
/// the behaviour the durable queue replaces.
pub(crate) const PENDING_STATUSES: [&str; 3] = ["queued", "running", "retrying"];

/// Event emitted to the UI whenever a job changes state.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct JobEvent {
    pub(crate) job_id: String,
    pub(crate) project_id: String,
    pub(crate) job_type: String,
    pub(crate) recording_id: Option<String>,
    pub(crate) status: String,
    pub(crate) progress: i64,
    pub(crate) attempt_no: i64,
    pub(crate) detail: Option<String>,
}

/// The closed set of work the engine knows how to run.
///
/// A job type outside this set is refused at enqueue time rather than
/// written as a row nothing will ever pick up. The old `create_job` accepted
/// any string, which is how nine buttons came to file rows that sat `queued`
/// until the next launch terminalised them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum JobKind {
    /// Post-meeting summarisation and Markdown export.
    ///
    /// Idempotent because [`crate::meeting_intel::summarize_and_export`]
    /// derives each summary row's id from (project, recording, kind), so a
    /// second attempt replaces the first rather than adding a second recap.
    SummaryGenerate,
    /// Transcribes chunks of a recording that no transcript segment covers.
    ///
    /// Idempotent by construction: the pass recomputes which chunks are
    /// missing on every run, so anything already transcribed is skipped.
    TranscriptRetry,
    /// Structural + LLM knowledge-graph build for a recording.
    ///
    /// Idempotent because the builder derives node and edge ids from the
    /// recording and label (`graph_build::det_node_id`) and deletes stale
    /// extractions for the recording before writing.
    GraphBuild,
    /// Splits a locally captured meeting's far side into individual
    /// speakers.
    ///
    /// Idempotent because the pass removes the previous *proposed* turns
    /// before writing new ones, and re-labels segments in place by id rather
    /// than deleting and re-inserting them — so a second run converges on the
    /// same attribution instead of stacking a second proposal beside the
    /// first or orphaning the evidence refs that cite those segments.
    SpeakerDiarize,
    /// Renders the recording's transcript as `.srt` and `.vtt`, plus a
    /// locally playable source WAV/MP3 when the source already provides one.
    ///
    /// Idempotent because both filenames derive from the recording id, so a
    /// retry overwrites its own previous output instead of leaving a second
    /// copy the ledger would then list twice.
    ExportRender,
    /// Turns a voice enrollment session into a template revision (contract
    /// `voice-identity-v1`, `jobs.new_kinds`). It has no recording: its only
    /// input ref is `enrollment:<session-id>`. P3a registers the kind without
    /// a worker, so every run fails permanently with `MODEL_NOT_SELECTED`.
    /// It is never offered through `create_job`.
    VoiceIdentityEnroll,
}

/// The `input_refs_json[0]` prefix of an enrollment subject. `input_refs[1]`
/// stays reserved for the transcription mode, so the subject lives in slot 0.
pub(crate) const ENROLLMENT_INPUT_PREFIX: &str = "enrollment:";

/// The failure every `voice.identity.enroll` run reports until P3b brings the
/// embedding worker and a selected model.
pub(crate) const MODEL_NOT_SELECTED: &str = "MODEL_NOT_SELECTED";

/// The transcript treatment carried independently from the durable job kind.
/// `transcript.detailed` is an input mode of the existing transcription job,
/// so it does not expand Genesis' checked job-type vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum TranscriptionMode {
    General,
    Detailed,
}

impl TranscriptionMode {
    fn input_ref(self) -> Option<&'static str> {
        match self {
            Self::General => None,
            Self::Detailed => Some("transcription-mode:detailed"),
        }
    }

    fn parse(value: Option<&str>) -> Option<Self> {
        match value {
            None => Some(Self::General),
            Some("transcription-mode:detailed") => Some(Self::Detailed),
            _ => None,
        }
    }
}

pub(crate) fn parse_job_request(raw: &str) -> Result<(JobKind, TranscriptionMode), String> {
    if raw.trim() == "transcript.detailed" {
        return Ok((JobKind::TranscriptRetry, TranscriptionMode::Detailed));
    }
    JobKind::parse(raw)
        .map(|kind| (kind, TranscriptionMode::General))
        .ok_or_else(|| format!("'{}' is not a job this build can run", raw.trim()))
}

impl JobKind {
    /// Every kind a user action may request, so callers that need the whole
    /// set — `parse`, the `runnable_job_types` command the UI checks itself
    /// against — derive it from one list instead of each keeping their own
    /// copy to drift. Internal kinds such as [`JobKind::VoiceIdentityEnroll`]
    /// are listed in [`JobKind::STORED`] only.
    pub(crate) const ALL: [JobKind; 5] = [
        JobKind::SummaryGenerate,
        JobKind::TranscriptRetry,
        JobKind::GraphBuild,
        JobKind::SpeakerDiarize,
        JobKind::ExportRender,
    ];

    /// The `jobs.type` string. These are the values already in existing
    /// ledgers, so they are a compatibility surface, not free naming.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            JobKind::SummaryGenerate => "summary.generate",
            JobKind::TranscriptRetry => "transcript.retry",
            JobKind::GraphBuild => "graph.build",
            JobKind::SpeakerDiarize => "speakers.diarize",
            JobKind::ExportRender => "export.render",
            JobKind::VoiceIdentityEnroll => "voice.identity.enroll",
        }
    }

    /// Every kind the engine reads back from the ledger: [`JobKind::ALL`]
    /// plus the internal kinds that only native services enqueue.
    pub(crate) const STORED: [JobKind; 6] = [
        JobKind::SummaryGenerate,
        JobKind::TranscriptRetry,
        JobKind::GraphBuild,
        JobKind::SpeakerDiarize,
        JobKind::ExportRender,
        JobKind::VoiceIdentityEnroll,
    ];

    /// Parses a kind a user action may request (`create_job`).
    pub(crate) fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        JobKind::ALL.into_iter().find(|kind| kind.as_str() == raw)
    }

    /// Parses a stored `jobs.type`, including internal kinds.
    pub(crate) fn parse_stored(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        JobKind::STORED
            .into_iter()
            .find(|kind| kind.as_str() == raw)
    }

    /// Thai label for job-event messages, matching the rest of the UI.
    pub(crate) fn label(self) -> &'static str {
        match self {
            JobKind::SummaryGenerate => "สรุปการประชุม",
            JobKind::TranscriptRetry => "ถอดเสียงส่วนที่ขาด",
            JobKind::GraphBuild => "สร้างกราฟความรู้",
            JobKind::SpeakerDiarize => "แยกเสียงผู้พูด",
            JobKind::ExportRender => "ส่งออกซับไตเติลและไฟล์เสียง",
            JobKind::VoiceIdentityEnroll => "ลงทะเบียนเสียง",
        }
    }

    /// Every recording kind runs against one recording; the id travels in
    /// `input_refs_json[0]`. `voice.identity.enroll` instead carries
    /// `enrollment:<session-id>` there and never a recording.
    fn requires_recording(self) -> bool {
        !matches!(self, JobKind::VoiceIdentityEnroll)
    }
}

/// Why a job stopped, and whether trying again could plausibly help.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JobFailure {
    pub(crate) code: &'static str,
    pub(crate) message: String,
    pub(crate) retryable: bool,
}

impl JobFailure {
    fn permanent(code: &'static str, message: impl Into<String>) -> Self {
        JobFailure {
            code,
            message: message.into(),
            retryable: false,
        }
    }

    fn transient(code: &'static str, message: impl Into<String>) -> Self {
        JobFailure {
            code,
            message: message.into(),
            retryable: true,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum RetryRoute {
    Pending,
    Routed,
    Legacy,
}

fn retry_route(source: &str) -> RetryRoute {
    match source {
        "routed_endpoint_pending" => RetryRoute::Pending,
        "routed_endpoint" => RetryRoute::Routed,
        _ => RetryRoute::Legacy,
    }
}

fn routed_failure(error: crate::live_meeting::RoutedTranscriptionError) -> JobFailure {
    match error {
        crate::live_meeting::RoutedTranscriptionError::Blocked => JobFailure::permanent(
            "routed_transcription_blocked",
            crate::live_meeting::ROUTED_TRANSCRIPTION_BLOCKED_REASON,
        ),
        crate::live_meeting::RoutedTranscriptionError::Revoked => JobFailure::permanent(
            "routed_transcription_revoked",
            crate::live_meeting::ROUTED_TRANSCRIPTION_REVOKED_REASON,
        ),
        crate::live_meeting::RoutedTranscriptionError::Failed(message) => {
            JobFailure::permanent("routed_transcription_failed", message)
        }
    }
}

fn transcription_failure(fallback_code: &'static str, message: String) -> JobFailure {
    if message == crate::routed_media_access::ROUTED_TRANSCRIPTION_UNAVAILABLE_REASON {
        JobFailure::permanent(
            crate::routed_media_access::ROUTED_TRANSCRIPTION_UNAVAILABLE_CODE,
            message,
        )
    } else {
        JobFailure::permanent(fallback_code, message)
    }
}

/// Decides whether an opaque error string from a handler describes a
/// condition that a later attempt could survive.
///
/// The underlying operations report `Result<_, String>`, so classification
/// has to key off the message. It defaults to **not** retryable, which is
/// the safe direction: refusing to retry a transient failure leaves an
/// honest `failed` row the user can requeue, whereas retrying a permanent
/// one burns the local model and — for any handler whose idempotency the
/// engine has mis-assumed — risks duplicating output.
///
/// Cloud admission has an explicit non-retryable prefix because its error may
/// originate from a local transport failure that is otherwise retryable. The
/// transient markers are the ones `graph_build::send_error_message` and
/// `call_llm` actually produce; `cloud_executor::is_connection_error` keys
/// off the same "LLM endpoint unreachable" text, so the three must not
/// drift apart.
pub(crate) fn classify(message: &str) -> JobFailure {
    const TRANSIENT: [&str; 4] = [
        "LLM endpoint unreachable",
        "LLM endpoint timed out",
        "LLM endpoint returned 5",
        "worker failure",
    ];
    if message.starts_with(crate::cloud_executor::CLOUD_ADMISSION_NON_RETRYABLE_PREFIX) {
        JobFailure::permanent("cloud_admission_blocked", message)
    } else if TRANSIENT.iter().any(|marker| message.contains(marker)) {
        JobFailure::transient("provider_unavailable", message)
    } else {
        JobFailure::permanent("job_failed", message)
    }
}

/// Delay before attempt `attempt_no + 1`, doubling from [`BASE_BACKOFF`] and
/// clamped at [`MAX_BACKOFF`].
pub(crate) fn backoff_for(attempt_no: i64) -> Duration {
    let steps = attempt_no.clamp(1, 16) - 1;
    let scaled = BASE_BACKOFF.saturating_mul(1u32 << steps.min(16));
    scaled.min(MAX_BACKOFF)
}

/// What the engine should do after a handler returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NextStep {
    /// Terminal success.
    Complete,
    /// Terminal failure — out of attempts, or a failure retrying cannot fix.
    Fail(JobFailure),
    /// Try again after the given delay, as attempt `attempt_no`.
    Retry {
        attempt_no: i64,
        delay: Duration,
        failure: JobFailure,
    },
    /// The user asked for this job to stop while it was running.
    Cancelled,
}

/// The retry policy, isolated from the worker so it can be exercised without
/// a Tauri app, a ledger, or a real handler.
pub(crate) fn next_step(
    outcome: Result<(), JobFailure>,
    attempt_no: i64,
    cancel_requested: bool,
) -> NextStep {
    // Cancellation wins over the handler's own result only when the handler
    // failed. A job that finished its work before the cancel landed did the
    // work — reporting it as cancelled would claim output exists that does
    // not, or that it does not exist when it does.
    match outcome {
        Ok(()) => NextStep::Complete,
        Err(failure) => {
            if cancel_requested {
                return NextStep::Cancelled;
            }
            if failure.retryable && attempt_no < MAX_ATTEMPTS {
                NextStep::Retry {
                    attempt_no: attempt_no + 1,
                    delay: backoff_for(attempt_no),
                    failure,
                }
            } else {
                NextStep::Fail(failure)
            }
        }
    }
}

/// A job waiting to run, and the earliest moment it may.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Scheduled {
    job_id: String,
    ready_at: Instant,
}

/// The in-memory view of the durable queue.
///
/// A `Vec` rather than a heap: the queue holds the jobs one user has asked
/// for, which is a handful, and keeping it a flat list makes "is this job
/// already queued?" — the dedupe check every enqueue does — a linear scan
/// instead of a second index that could disagree with the first.
#[derive(Debug, Default)]
pub(crate) struct Schedule {
    entries: Vec<Scheduled>,
}

impl Schedule {
    /// Adds a job unless it is already scheduled. Returns whether it was
    /// added, so a duplicate enqueue is visible rather than silent.
    pub(crate) fn insert(&mut self, job_id: String, ready_at: Instant) -> bool {
        if self.contains(&job_id) {
            return false;
        }
        self.entries.push(Scheduled { job_id, ready_at });
        true
    }

    pub(crate) fn remove(&mut self, job_id: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|entry| entry.job_id != job_id);
        before != self.entries.len()
    }

    pub(crate) fn contains(&self, job_id: &str) -> bool {
        self.entries.iter().any(|entry| entry.job_id == job_id)
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Removes and returns the job that has been ready longest, or `None` if
    /// nothing is ready yet. Oldest-ready-first rather than
    /// insertion-order-first so a job whose backoff has expired is not
    /// starved behind one that is still waiting.
    pub(crate) fn take_ready(&mut self, at: Instant) -> Option<String> {
        let (index, _) = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.ready_at <= at)
            .min_by_key(|(_, entry)| entry.ready_at)?;
        Some(self.entries.remove(index).job_id)
    }

    /// How long to park before something becomes ready. `None` means the
    /// queue is empty; `Some(ZERO)` means something is ready now.
    pub(crate) fn next_wait(&self, at: Instant) -> Option<Duration> {
        self.entries
            .iter()
            .map(|entry| entry.ready_at.saturating_duration_since(at))
            .min()
    }
}

/// What a cancel request actually achieved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum CancelOutcome {
    /// The job had not started; it is `cancelled` now and will not run.
    Cancelled,
    /// The job is inside a handler that has no cancellation point. The
    /// request is recorded and applied when the handler returns, so the work
    /// currently in flight still completes or fails on its own terms.
    RequestedWhileRunning,
    /// Nothing pending under that id — already finished, or never existed.
    NotPending,
}

#[derive(Default)]
struct EngineState {
    schedule: Schedule,
    /// Jobs the user asked to stop. Entries are removed as they are applied.
    cancelling: HashSet<String>,
    /// Jobs the user started with "use confirmed person names". Memory only:
    /// a restart drops it and the job falls back to anonymous speaker labels,
    /// which is the safe direction.
    confirmed_names: HashSet<String>,
    running: Option<String>,
    shutdown: bool,
}

struct Inner {
    storage: Arc<genesis_block_native::Storage>,
    state: Mutex<EngineState>,
    wake: Condvar,
    worker: Mutex<Option<JoinHandle<()>>>,
}

/// Handle to the running engine, held in `AppState`.
#[derive(Clone)]
pub(crate) struct JobEngine {
    inner: Arc<Inner>,
}

/// One job as the worker needs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JobRow {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) kind: JobKind,
    pub(crate) transcription_mode: TranscriptionMode,
    pub(crate) status: String,
    pub(crate) attempt_no: i64,
    pub(crate) recording_id: Option<String>,
    /// The enrollment session of a `voice.identity.enroll` job, parsed from
    /// `enrollment:<id>`. Never read as a recording id.
    pub(crate) enrollment_id: Option<String>,
    /// When the job was first queued. Carried through every rewrite because
    /// a retry is the same job, not a new one: `list_jobs` orders by this,
    /// so restamping it on attempt two would jump a week-old failure to the
    /// top of the list and hide how long it had been failing.
    pub(crate) created_at: String,
}

/// Reads the first element of a `input_refs_json` value, which may arrive as
/// a JSON array or as a string holding one.
///
/// An `enrollment:<id>` subject is not a recording, so it is never returned
/// here; see [`enrollment_input_ref`].
pub(crate) fn first_input_ref(value: Option<&serde_json::Value>) -> Option<String> {
    raw_first_input_ref(value).filter(|first| !first.starts_with(ENROLLMENT_INPUT_PREFIX))
}

/// The enrollment session id of an `enrollment:<id>` first input ref.
pub(crate) fn enrollment_input_ref(value: Option<&serde_json::Value>) -> Option<String> {
    raw_first_input_ref(value)?
        .strip_prefix(ENROLLMENT_INPUT_PREFIX)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

fn raw_first_input_ref(value: Option<&serde_json::Value>) -> Option<String> {
    let value = value?;
    if let Some(array) = value.as_array() {
        return array
            .first()
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
    }
    let raw = value.as_str()?;
    serde_json::from_str::<Vec<String>>(raw)
        .ok()
        .and_then(|refs| refs.into_iter().next())
}

/// The `input_refs_json` a job row is written with. Slot 0 is the subject
/// (recording id or `enrollment:<id>`); slot 1 stays the transcription mode.
fn job_input_refs(
    recording_id: Option<&str>,
    enrollment_id: Option<&str>,
    transcription_mode: TranscriptionMode,
) -> Vec<String> {
    let mut refs: Vec<String> = recording_id.map(str::to_owned).into_iter().collect();
    if let Some(enrollment_id) = enrollment_id {
        refs.push(format!("{ENROLLMENT_INPUT_PREFIX}{enrollment_id}"));
    }
    if let Some(mode_ref) = transcription_mode.input_ref() {
        refs.push(mode_ref.to_string());
    }
    refs
}

impl JobEngine {
    /// Builds the engine without starting its worker.
    ///
    /// Construction and start are separate because the handlers reach back
    /// into `AppState` (the transcript pass needs the whisper runtime), so
    /// the worker must not run until `app.manage(state)` has happened — and
    /// the engine has to exist before that, because it lives inside the very
    /// state being managed. Enqueueing before the worker starts is safe: the
    /// row is committed and the schedule holds it until there is a worker.
    pub(crate) fn new(storage: Arc<genesis_block_native::Storage>) -> JobEngine {
        JobEngine {
            inner: Arc::new(Inner {
                storage,
                state: Mutex::new(EngineState::default()),
                wake: Condvar::new(),
                worker: Mutex::new(None),
            }),
        }
    }

    /// Starts the worker thread. Call once, after the app state is managed.
    pub(crate) fn start_worker(&self, app: tauri::AppHandle) {
        let worker = self.clone();
        let handle = std::thread::Builder::new()
            .name("fung-job-engine".into())
            .spawn(move || worker_loop(worker, app))
            .expect("job engine worker thread must spawn");
        let mut stored = self
            .inner
            .worker
            .lock()
            .expect("job worker handle mutex poisoned");
        assert!(stored.is_none(), "job engine worker can start only once");
        *stored = Some(handle);
    }

    /// Rebuilds the in-memory queue from the ledger.
    ///
    /// A row left `running` belongs to a process that no longer exists, so
    /// it is re-queued as a fresh attempt if it has attempts left and failed
    /// otherwise — the same judgement `recovery` makes, except that here
    /// something exists to pick the work back up.
    pub(crate) fn adopt_pending(&self) -> Result<usize, String> {
        let mut adopted = 0usize;
        for status in PENDING_STATUSES {
            for job in self.pending_rows(status)? {
                if job.status == "running" {
                    if job.attempt_no >= MAX_ATTEMPTS {
                        let _ = crate::set_job_status(
                            &self.inner.storage,
                            &job.id,
                            "failed",
                            None,
                            Some(&format!(
                                "interrupted: {} was still running when FUNG last exited, and had no attempts left",
                                job.kind.as_str()
                            )),
                        );
                        continue;
                    }
                    let next = job.attempt_no + 1;
                    if let Err(error) = self.write_attempt(&job, "queued", next, Some(&format!(
                        "interrupted: {} was still running when FUNG last exited — retrying as attempt {next}",
                        job.kind.as_str()
                    ))) {
                        crate::logging::log_line!("[jobs] could not re-queue {}: {error}", job.id);
                        continue;
                    }
                }
                let mut state = self.inner.state.lock().expect("job engine state poisoned");
                if state.schedule.insert(job.id.clone(), Instant::now()) {
                    adopted += 1;
                }
            }
        }
        self.inner.wake.notify_all();
        Ok(adopted)
    }

    pub(crate) fn wants_confirmed_names(&self, job_id: &str) -> bool {
        self.inner
            .state
            .lock()
            .expect("job engine state poisoned")
            .confirmed_names
            .contains(job_id)
    }

    /// Queues a job, or returns the id of the equivalent one already
    /// pending.
    ///
    /// Deduplication is not a nicety: pressing "Generate recap" three times
    /// must not run three summarisations against the same recording, both
    /// because each occupies the local model for minutes and because the
    /// third would overwrite the second's output while the second was still
    /// producing it.
    pub(crate) fn enqueue(
        &self,
        kind: JobKind,
        project_id: &str,
        recording_id: Option<&str>,
    ) -> Result<String, String> {
        self.enqueue_with_transcription_mode(
            kind,
            project_id,
            recording_id,
            TranscriptionMode::General,
        )
    }

    pub(crate) fn enqueue_with_transcription_mode(
        &self,
        kind: JobKind,
        project_id: &str,
        recording_id: Option<&str>,
        transcription_mode: TranscriptionMode,
    ) -> Result<String, String> {
        self.enqueue_with_options(kind, project_id, recording_id, transcription_mode, false)
    }

    /// [`Self::enqueue_with_transcription_mode`] for a user action that may
    /// ask for confirmed person names.
    ///
    /// Deduplication only reuses a pending job whose naming choice is the
    /// same, so an anonymous request never turns into a named output or the
    /// reverse. A named request never attaches to a job that is already
    /// running: that run may have resolved its labels already, so a new job
    /// is queued behind it instead. The flag is set before the job is
    /// scheduled, so the worker cannot start it without the flag, and it is
    /// dropped once the job reaches a terminal state.
    pub(crate) fn enqueue_with_options(
        &self,
        kind: JobKind,
        project_id: &str,
        recording_id: Option<&str>,
        transcription_mode: TranscriptionMode,
        use_confirmed_names: bool,
    ) -> Result<String, String> {
        if transcription_mode == TranscriptionMode::Detailed && kind != JobKind::TranscriptRetry {
            return Err("detailed transcription mode requires transcript.retry".to_string());
        }
        if kind == JobKind::VoiceIdentityEnroll {
            return Err(
                "voice.identity.enroll is queued only by the enrollment service".to_string(),
            );
        }
        if kind.requires_recording() && recording_id.is_none() {
            return Err(format!("{} needs a recording", kind.as_str()));
        }
        if use_confirmed_names && !matches!(kind, JobKind::ExportRender | JobKind::SummaryGenerate)
        {
            return Err(
                "useConfirmedNames applies only to export.render and summary.generate".to_string(),
            );
        }
        let candidates = self.find_pending(kind, project_id, recording_id, transcription_mode)?;
        {
            let state = self.inner.state.lock().expect("job engine state poisoned");
            let reusable = candidates.iter().find(|(id, status)| {
                state.confirmed_names.contains(id) == use_confirmed_names
                    && !(use_confirmed_names && status == "running")
            });
            if let Some((existing, _)) = reusable {
                return Ok(existing.clone());
            }
        }

        let id = Uuid::new_v4().to_string();
        let timestamp = now();
        let refs = job_input_refs(recording_id, None, transcription_mode);
        let commit = || {
            genesis_adapter::commit_rows(
                &self.inner.storage,
                vec![
                    genesis_adapter::upsert(
                        "jobs",
                        serde_json::json!({
                            "id": id, "project_id": project_id, "type": kind.as_str(),
                            "status": "queued", "progress": 0,
                            "input_refs_json": refs, "output_refs_json": [],
                            "provider_id": null, "error_code": null, "error_message": null,
                            "attempt_no": 1, "started_at": null, "finished_at": null,
                            "created_at": timestamp, "updated_at": timestamp,
                        }),
                    ),
                    genesis_adapter::upsert(
                        "job_events",
                        serde_json::json!({
                            "id": Uuid::new_v4().to_string(), "job_id": id, "status": "queued",
                            "message": format!("{} เข้าคิวแล้ว", kind.label()),
                            "created_at": timestamp,
                        }),
                    ),
                ],
            )
        };
        self.commit_new_job(&id, use_confirmed_names, commit)?;
        Ok(id)
    }

    /// Commits a new job row and schedules it. A naming request is reserved
    /// under the state lock *before* the row becomes visible, so a concurrent
    /// anonymous enqueue that finds the row through [`Self::find_pending`]
    /// already sees it as named and does not reuse it. The reservation is
    /// released if the commit fails.
    fn commit_new_job(
        &self,
        id: &str,
        use_confirmed_names: bool,
        commit: impl FnOnce() -> Result<(), String>,
    ) -> Result<(), String> {
        if use_confirmed_names {
            self.inner
                .state
                .lock()
                .expect("job engine state poisoned")
                .confirmed_names
                .insert(id.to_owned());
        }
        if let Err(error) = commit() {
            if use_confirmed_names {
                self.inner
                    .state
                    .lock()
                    .expect("job engine state poisoned")
                    .confirmed_names
                    .remove(id);
            }
            return Err(error);
        }
        let mut state = self.inner.state.lock().expect("job engine state poisoned");
        state.schedule.insert(id.to_owned(), Instant::now());
        drop(state);
        self.inner.wake.notify_all();
        Ok(())
    }

    /// Enqueues one job under a caller-persisted ID. Product MCP writes this
    /// ID into its durable operation intent before calling here, so replay can
    /// safely discover or recreate the exact same job after interruption.
    pub(crate) fn enqueue_with_transcription_mode_for_id(
        &self,
        id: &str,
        kind: JobKind,
        project_id: &str,
        recording_id: Option<&str>,
        transcription_mode: TranscriptionMode,
    ) -> Result<String, String> {
        if id.trim().is_empty() {
            return Err("job id must not be empty".to_owned());
        }
        if transcription_mode == TranscriptionMode::Detailed && kind != JobKind::TranscriptRetry {
            return Err("detailed transcription mode requires transcript.retry".to_string());
        }
        if kind == JobKind::VoiceIdentityEnroll {
            return Err(
                "voice.identity.enroll is queued only by the enrollment service".to_string(),
            );
        }
        if kind.requires_recording() && recording_id.is_none() {
            return Err(format!("{} needs a recording", kind.as_str()));
        }
        if let Some(existing) = self.load(id)? {
            if existing.project_id != project_id
                || existing.kind != kind
                || existing.recording_id.as_deref() != recording_id
                || existing.transcription_mode != transcription_mode
            {
                return Err("persisted job id belongs to a different operation".to_owned());
            }
            if existing.status == "queued" {
                let mut state = self.inner.state.lock().expect("job engine state poisoned");
                state.schedule.insert(id.to_owned(), Instant::now());
                drop(state);
                self.inner.wake.notify_all();
            }
            return Ok(id.to_owned());
        }

        let timestamp = now();
        let refs = job_input_refs(recording_id, None, transcription_mode);
        genesis_adapter::commit_rows(
            &self.inner.storage,
            vec![
                genesis_adapter::upsert(
                    "jobs",
                    serde_json::json!({
                        "id": id, "project_id": project_id, "type": kind.as_str(),
                        "status": "queued", "progress": 0,
                        "input_refs_json": refs, "output_refs_json": [],
                        "provider_id": null, "error_code": null, "error_message": null,
                        "attempt_no": 1, "started_at": null, "finished_at": null,
                        "created_at": timestamp, "updated_at": timestamp,
                    }),
                ),
                genesis_adapter::upsert(
                    "job_events",
                    serde_json::json!({
                        "id": Uuid::new_v4().to_string(), "job_id": id, "status": "queued",
                        "message": format!("{} เข้าคิวแล้ว", kind.label()),
                        "created_at": timestamp,
                    }),
                ),
            ],
        )?;

        let mut state = self.inner.state.lock().expect("job engine state poisoned");
        state.schedule.insert(id.to_owned(), Instant::now());
        drop(state);
        self.inner.wake.notify_all();
        Ok(id.to_owned())
    }

    /// Queues `voice.identity.enroll` for one enrollment session, or returns
    /// the pending job for the same session. The job carries no recording;
    /// its only input ref is `enrollment:<session-id>`. P3b's enrollment
    /// commit is its first production caller.
    #[allow(dead_code)]
    pub(crate) fn enqueue_voice_enrollment(
        &self,
        project_id: &str,
        enrollment_id: &str,
    ) -> Result<String, String> {
        if enrollment_id.is_empty()
            || enrollment_id.len() > 128
            || enrollment_id.chars().any(char::is_control)
        {
            return Err("enrollment id is invalid".to_string());
        }
        if let Some((id, _)) = self
            .pending_voice_enrollment_jobs(enrollment_id)?
            .into_iter()
            .next()
        {
            return Ok(id);
        }
        let kind = JobKind::VoiceIdentityEnroll;
        let id = Uuid::new_v4().to_string();
        let timestamp = now();
        let refs = job_input_refs(None, Some(enrollment_id), TranscriptionMode::General);
        let commit = || {
            genesis_adapter::commit_rows(
                &self.inner.storage,
                vec![
                    genesis_adapter::upsert(
                        "jobs",
                        serde_json::json!({
                            "id": id, "project_id": project_id, "type": kind.as_str(),
                            "status": "queued", "progress": 0,
                            "input_refs_json": refs, "output_refs_json": [],
                            "provider_id": null, "error_code": null, "error_message": null,
                            "attempt_no": 1, "started_at": null, "finished_at": null,
                            "created_at": timestamp, "updated_at": timestamp,
                        }),
                    ),
                    genesis_adapter::upsert(
                        "job_events",
                        serde_json::json!({
                            "id": Uuid::new_v4().to_string(), "job_id": id, "status": "queued",
                            "message": format!("{} เข้าคิวแล้ว", kind.label()),
                            "created_at": timestamp,
                        }),
                    ),
                ],
            )
        };
        self.commit_new_job(&id, false, commit)?;
        Ok(id)
    }

    /// Cancels every pending `voice.identity.enroll` job of one enrollment
    /// session (voice revoke and enrollment cancel). A job already inside a
    /// handler is marked for cancellation like any other.
    pub(crate) fn cancel_voice_enrollment(&self, enrollment_id: &str) -> Vec<CancelOutcome> {
        self.pending_voice_enrollment_jobs(enrollment_id)
            .unwrap_or_default()
            .into_iter()
            .map(|(id, _)| self.cancel(&id))
            .collect()
    }

    fn pending_voice_enrollment_jobs(
        &self,
        enrollment_id: &str,
    ) -> Result<Vec<(String, String)>, String> {
        let mut matches = Vec::new();
        for status in PENDING_STATUSES {
            for job in self.pending_rows(status)? {
                if job.kind == JobKind::VoiceIdentityEnroll
                    && job.enrollment_id.as_deref() == Some(enrollment_id)
                {
                    matches.push((job.id, job.status));
                }
            }
        }
        Ok(matches)
    }

    /// Asks for a job to stop. See [`CancelOutcome`] for what that means in
    /// each case — a running handler is not interrupted.
    pub(crate) fn cancel(&self, job_id: &str) -> CancelOutcome {
        let mut state = self.inner.state.lock().expect("job engine state poisoned");
        if state.schedule.remove(job_id) {
            state.confirmed_names.remove(job_id);
            drop(state);
            let _ = crate::set_job_status(
                &self.inner.storage,
                job_id,
                "cancelled",
                None,
                Some("ยกเลิกโดยผู้ใช้ก่อนเริ่มทำงาน"),
            );
            return CancelOutcome::Cancelled;
        }
        if state.running.as_deref() == Some(job_id) {
            state.cancelling.insert(job_id.to_string());
            return CancelOutcome::RequestedWhileRunning;
        }
        CancelOutcome::NotPending
    }

    /// How many jobs are waiting. Used by the health surface and tests.
    pub(crate) fn queue_depth(&self) -> usize {
        self.inner
            .state
            .lock()
            .expect("job engine state poisoned")
            .schedule
            .len()
    }

    /// Stops the worker after the job in flight finishes. Queued work stays
    /// queued in the ledger and is adopted on the next launch.
    pub(crate) fn shutdown(&self) {
        let mut state = self.inner.state.lock().expect("job engine state poisoned");
        state.shutdown = true;
        drop(state);
        self.inner.wake.notify_all();
    }

    /// Stops new work and waits for the current handler to finish before its
    /// Genesis storage can be checkpointed by application shutdown. `None`
    /// waits for as long as the handler runs; `Some(limit)` gives up after
    /// `limit`.
    ///
    /// Returns `true` when the worker has exited (or never started), and
    /// `false` when it was still inside a handler at the deadline. A handler
    /// has no cancellation point, so a `false` worker keeps running until the
    /// process exits; the caller must treat its storage as still in use.
    pub(crate) fn shutdown_and_wait_within(&self, limit: Option<Duration>) -> bool {
        self.shutdown();
        let worker = self
            .inner
            .worker
            .lock()
            .expect("job worker handle mutex poisoned")
            .take();
        let Some(worker) = worker else {
            return true;
        };
        let outcome = match limit {
            Some(limit) => join_within(worker, limit),
            None => {
                if worker.join().is_ok() {
                    JoinOutcome::Joined
                } else {
                    JoinOutcome::Panicked
                }
            }
        };
        match outcome {
            JoinOutcome::Joined => true,
            JoinOutcome::Panicked => {
                crate::logging::log_line!("job engine worker panicked during shutdown");
                true
            }
            JoinOutcome::TimedOut => false,
        }
    }

    /// Stops the worker from taking new work and reports the job it is
    /// running, if any. Both happen under one lock, so no job can start
    /// between the check and the stop: a `None` here means the worker is idle
    /// and will exit without running anything else. Queued work stays queued
    /// in the ledger, exactly as with [`JobEngine::shutdown`].
    ///
    /// A worker thread that has already exited runs nothing, whatever its
    /// last state says, so it never holds a close open.
    pub(crate) fn stop_accepting_work(&self) -> Option<String> {
        let mut state = self
            .inner
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.shutdown = true;
        let running = state.running.clone();
        drop(state);
        self.inner.wake.notify_all();
        if self.worker_finished() {
            return None;
        }
        running
    }

    /// The id of the job inside a handler right now.
    #[cfg(test)]
    pub(crate) fn running_job_id(&self) -> Option<String> {
        self.inner
            .state
            .lock()
            .expect("job engine state poisoned")
            .running
            .clone()
    }

    /// Thai label of a job's kind, for user-facing messages. Falls back to a
    /// generic label when the row cannot be read.
    pub(crate) fn job_label(&self, job_id: &str) -> &'static str {
        match self.load(job_id) {
            Ok(Some(job)) => job.kind.label(),
            _ => "งานเบื้องหลัง",
        }
    }

    /// Whether the worker thread has exited (or was never started).
    pub(crate) fn worker_finished(&self) -> bool {
        self.inner
            .worker
            .lock()
            .expect("job worker handle mutex poisoned")
            .as_ref()
            .is_none_or(JoinHandle::is_finished)
    }

    fn find_pending(
        &self,
        kind: JobKind,
        project_id: &str,
        recording_id: Option<&str>,
        transcription_mode: TranscriptionMode,
    ) -> Result<Vec<(String, String)>, String> {
        let mut matches = Vec::new();
        for status in PENDING_STATUSES {
            for job in self.pending_rows(status)? {
                if job.kind == kind
                    && job.project_id == project_id
                    && job.recording_id.as_deref() == recording_id
                    && job.transcription_mode == transcription_mode
                {
                    matches.push((job.id, job.status));
                }
            }
        }
        Ok(matches)
    }

    /// Rows in one non-terminal status whose type the engine can run.
    ///
    /// The engine deliberately ignores pending rows of any other type: they
    /// belong to no handler, and [`crate::recovery`] terminalises them so
    /// they do not spin forever.
    fn pending_rows(&self, status: &str) -> Result<Vec<JobRow>, String> {
        let rows = genesis_adapter::query(
            &self.inner.storage,
            "jobs",
            &[
                "id",
                "project_id",
                "type",
                "status",
                "attempt_no",
                "input_refs_json",
                "created_at",
            ],
            vec![genesis_adapter::eq(
                "jobs",
                "status",
                serde_json::json!(status),
            )],
            GENESIS_QUERY_LIMIT,
        )?;
        Ok(rows.iter().filter_map(job_row_from).collect())
    }

    fn load(&self, job_id: &str) -> Result<Option<JobRow>, String> {
        let rows = genesis_adapter::query(
            &self.inner.storage,
            "jobs",
            &[
                "id",
                "project_id",
                "type",
                "status",
                "attempt_no",
                "input_refs_json",
                "created_at",
            ],
            vec![genesis_adapter::eq("jobs", "id", serde_json::json!(job_id))],
            1,
        )?;
        Ok(rows.first().and_then(job_row_from))
    }

    /// Writes a status change that also moves `attempt_no`.
    ///
    /// `set_job_status` deliberately preserves `attempt_no`, so the engine
    /// needs its own path for the one thing that changes it: starting a new
    /// attempt.
    fn write_attempt(
        &self,
        job: &JobRow,
        status: &str,
        attempt_no: i64,
        message: Option<&str>,
    ) -> Result<(), String> {
        let timestamp = now();
        let refs = job_input_refs(
            job.recording_id.as_deref(),
            job.enrollment_id.as_deref(),
            job.transcription_mode,
        );
        genesis_adapter::commit_rows(
            &self.inner.storage,
            vec![
                genesis_adapter::upsert(
                    "jobs",
                    serde_json::json!({
                        "id": job.id, "project_id": job.project_id, "type": job.kind.as_str(),
                        "status": status, "progress": 0,
                        "input_refs_json": refs, "output_refs_json": [],
                        "provider_id": null, "error_code": null,
                        "error_message": message, "attempt_no": attempt_no,
                        "started_at": null, "finished_at": null,
                        "created_at": job.created_at, "updated_at": timestamp,
                    }),
                ),
                genesis_adapter::upsert(
                    "job_events",
                    serde_json::json!({
                        "id": Uuid::new_v4().to_string(), "job_id": job.id, "status": status,
                        "message": message.unwrap_or(status), "created_at": timestamp,
                    }),
                ),
            ],
        )
    }
}

fn job_row_from(row: &serde_json::Value) -> Option<JobRow> {
    let id = row.get("jobs.id")?.as_str()?.to_string();
    let kind = JobKind::parse_stored(row.get("jobs.type")?.as_str()?)?;
    let input_refs = row.get("jobs.input_refs_json").and_then(|value| {
        value.as_array().cloned().or_else(|| {
            value
                .as_str()
                .and_then(|raw| serde_json::from_str::<Vec<serde_json::Value>>(raw).ok())
        })
    });
    let mode_ref = input_refs
        .as_ref()
        .and_then(|refs| refs.get(1))
        .and_then(serde_json::Value::as_str);
    let transcription_mode = TranscriptionMode::parse(mode_ref)?;
    if transcription_mode == TranscriptionMode::Detailed && kind != JobKind::TranscriptRetry {
        return None;
    }
    let enrollment_id = enrollment_input_ref(row.get("jobs.input_refs_json"));
    // An enrollment job needs its enrollment subject; no other kind may carry
    // one, so an `enrollment:` ref can never be read as a recording.
    if (kind == JobKind::VoiceIdentityEnroll) != enrollment_id.is_some() {
        return None;
    }
    Some(JobRow {
        id,
        project_id: row.get("jobs.project_id")?.as_str()?.to_string(),
        kind,
        transcription_mode,
        status: row
            .get("jobs.status")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
        attempt_no: row
            .get("jobs.attempt_no")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or(1),
        recording_id: first_input_ref(row.get("jobs.input_refs_json")),
        enrollment_id,
        created_at: row
            .get("jobs.created_at")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_string(),
    })
}

/// How a bounded join ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum JoinOutcome {
    Joined,
    Panicked,
    /// The thread was still running at the deadline. Its handle is dropped,
    /// which detaches it; it ends with the process.
    TimedOut,
}

/// How often a bounded join checks the thread.
const JOIN_POLL: Duration = Duration::from_millis(25);

/// Joins `handle` if it finishes within `limit`.
///
/// `JoinHandle` has no timed join, so this polls `is_finished` and joins only
/// once the join cannot block.
pub(crate) fn join_within(handle: JoinHandle<()>, limit: Duration) -> JoinOutcome {
    let deadline = Instant::now() + limit;
    loop {
        if handle.is_finished() {
            return if handle.join().is_ok() {
                JoinOutcome::Joined
            } else {
                JoinOutcome::Panicked
            };
        }
        let now = Instant::now();
        if now >= deadline {
            return JoinOutcome::TimedOut;
        }
        std::thread::sleep(JOIN_POLL.min(deadline - now));
    }
}

fn worker_loop(engine: JobEngine, app: tauri::AppHandle) {
    loop {
        let job_id = {
            let inner = &engine.inner;
            let mut state = inner.state.lock().expect("job engine state poisoned");
            loop {
                if state.shutdown {
                    return;
                }
                if let Some(id) = state.schedule.take_ready(Instant::now()) {
                    state.running = Some(id.clone());
                    break id;
                }
                let wait = state
                    .next_wait_or_park(Instant::now())
                    .unwrap_or(IDLE_PARK)
                    .max(Duration::from_millis(50));
                let (guard, _) = inner
                    .wake
                    .wait_timeout(state, wait)
                    .expect("job engine state poisoned");
                state = guard;
            }
        };

        let finished = RunningJobGuard {
            engine: &engine,
            job_id,
        };
        run_one(&engine, &app, &finished.job_id);
        drop(finished);
    }
}

/// Clears the worker's "running" mark when a job ends, including when its
/// handler panics. Without this a panic would leave a stale running id, and
/// every later close request would wait for a job that no longer exists.
struct RunningJobGuard<'a> {
    engine: &'a JobEngine,
    job_id: String,
}

impl Drop for RunningJobGuard<'_> {
    fn drop(&mut self) {
        // A panic may have poisoned the lock; the state itself is still the
        // best record of what is queued, so recover it rather than abort.
        let mut state = self
            .engine
            .inner
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.running.as_deref() == Some(self.job_id.as_str()) {
            state.running = None;
        }
        state.cancelling.remove(&self.job_id);
        // A job that is not rescheduled has reached a terminal state (or was
        // dropped); its naming request ends with it.
        if !state.schedule.contains(&self.job_id) {
            state.confirmed_names.remove(&self.job_id);
        }
    }
}

impl EngineState {
    fn next_wait_or_park(&self, at: Instant) -> Option<Duration> {
        self.schedule.next_wait(at)
    }
}

/// Runs one job end to end: claim, dispatch, record.
fn run_one(engine: &JobEngine, app: &tauri::AppHandle, job_id: &str) {
    let job = match engine.load(job_id) {
        Ok(Some(job)) => job,
        // The row vanished or its type is no longer one the engine handles.
        // Dropping it is correct — there is nothing to run and nothing to
        // report against.
        Ok(None) => return,
        Err(error) => {
            crate::logging::log_line!("[jobs] could not load {job_id}: {error}");
            return;
        }
    };

    if let Err(error) =
        crate::set_job_status(&engine.inner.storage, &job.id, "running", Some(0), None)
    {
        crate::logging::log_line!("[jobs] could not claim {job_id}: {error}");
        return;
    }
    emit(app, &job, "running", 0, None);

    let outcome = dispatch(app, &engine.inner.storage, &job);

    let cancel_requested = {
        let state = engine
            .inner
            .state
            .lock()
            .expect("job engine state poisoned");
        state.cancelling.contains(&job.id)
    };

    match next_step(outcome, job.attempt_no, cancel_requested) {
        NextStep::Complete => {
            let _ =
                crate::set_job_status(&engine.inner.storage, &job.id, "completed", Some(100), None);
            emit(app, &job, "completed", 100, None);
            if job.kind == JobKind::TranscriptRetry
                && job.transcription_mode == TranscriptionMode::General
            {
                if let Some(recording_id) = job.recording_id.as_deref() {
                    let routed_completed =
                        genesis_adapter::capture(&engine.inner.storage, recording_id).is_ok_and(
                            |recording| {
                                recording.project_id == job.project_id
                                    && recording.source == "routed_endpoint"
                                    && recording.status == "completed"
                            },
                        );
                    if routed_completed {
                        if let Some(state) = app.try_state::<crate::AppState>() {
                            if Arc::ptr_eq(&engine.inner.storage, &state.genesis) {
                                crate::meeting_intel::queue_post_meeting(
                                    app,
                                    &state.jobs,
                                    &job.project_id,
                                    recording_id,
                                    true,
                                );
                            }
                        }
                    }
                }
            }
        }
        NextStep::Cancelled => {
            let _ = crate::set_job_status(
                &engine.inner.storage,
                &job.id,
                "cancelled",
                None,
                Some("ยกเลิกโดยผู้ใช้ระหว่างทำงาน"),
            );
            emit(app, &job, "cancelled", 0, None);
        }
        NextStep::Fail(failure) => {
            let _ = crate::set_job_status_with_error_code(
                &engine.inner.storage,
                &job.id,
                "failed",
                None,
                Some(failure.code),
                Some(&failure.message),
            );
            emit(app, &job, "failed", 0, Some(failure.message));
        }
        NextStep::Retry {
            attempt_no,
            delay,
            failure,
        } => {
            let detail = format!(
                "{} — ลองใหม่ครั้งที่ {attempt_no} ใน {} วินาที",
                failure.message,
                delay.as_secs()
            );
            if let Err(error) = engine.write_attempt(&job, "retrying", attempt_no, Some(&detail)) {
                crate::logging::log_line!(
                    "[jobs] could not schedule retry for {}: {error}",
                    job.id
                );
                let _ = crate::set_job_status(
                    &engine.inner.storage,
                    &job.id,
                    "failed",
                    None,
                    Some(&failure.message),
                );
                emit(app, &job, "failed", 0, Some(failure.message));
                return;
            }
            let mut state = engine
                .inner
                .state
                .lock()
                .expect("job engine state poisoned");
            state
                .schedule
                .insert(job.id.clone(), Instant::now() + delay);
            drop(state);
            engine.inner.wake.notify_all();
            emit(app, &job, "retrying", 0, Some(detail));
        }
    }
}

/// Speaker labels to apply for one run, or empty for the original labels.
///
/// Names are used only when the user started this job with "use confirmed
/// names" **and** the owner session is still unlocked now. Any resolver
/// failure falls back to the original labels instead of failing the job.
pub(crate) fn confirmed_name_overrides<S>(
    flagged: bool,
    session: Option<&S>,
    resolve: impl FnOnce(
        &S,
    ) -> Result<
        std::collections::HashMap<String, genesis_adapter::ResolvedName>,
        String,
    >,
) -> std::collections::HashMap<String, String> {
    let (true, Some(session)) = (flagged, session) else {
        return std::collections::HashMap::new();
    };
    resolve(session)
        .map(|names| {
            names
                .into_iter()
                .filter(|(_, name)| name.source == genesis_adapter::RESOLVED_NAME_SOURCE)
                .map(|(speaker_id, name)| (speaker_id, name.label))
                .collect()
        })
        .unwrap_or_default()
}

/// Warns on the export's own trail when it leaves the volume nearly full.
fn note_export_disk_space(
    storage: &genesis_block_native::Storage,
    job_id: &str,
    exports: &[crate::audio_export::AudioExport],
) {
    if let Some(export) = exports.first() {
        crate::note_low_disk_space(storage, job_id, std::path::Path::new(&export.file_path));
    }
}

fn confirmed_names_for_job(
    app: &tauri::AppHandle,
    storage: &Arc<genesis_block_native::Storage>,
    job: &JobRow,
    recording_id: &str,
) -> Option<std::collections::HashMap<String, String>> {
    let state = app.try_state::<crate::AppState>()?;
    let flagged = state.jobs.wants_confirmed_names(&job.id);
    if !flagged {
        return None;
    }
    // Clone out of the mutex so the lock is not held across the resolver.
    let session = state
        .meeting_owner_session
        .lock()
        .ok()
        .and_then(|owner| owner.clone());
    let names = confirmed_name_overrides(flagged, session.as_ref(), |session| {
        genesis_adapter::resolve_confirmed_speaker_names(
            storage,
            session,
            &job.project_id,
            recording_id,
        )
    });
    (!names.is_empty()).then_some(names)
}

/// Runs the kinds that have no recording. P3a has no embedding worker or
/// selected model, so an enrollment job fails permanently and cleanly with
/// `MODEL_NOT_SELECTED` instead of reaching the recording handlers.
fn dispatch_without_recording(job: &JobRow) -> Option<Result<(), JobFailure>> {
    match job.kind {
        JobKind::VoiceIdentityEnroll => Some(Err(JobFailure::permanent(
            MODEL_NOT_SELECTED,
            "ยังไม่ได้เลือกโมเดลจำเสียง จึงยังลงทะเบียนเสียงไม่ได้",
        ))),
        _ => None,
    }
}

/// Maps a job to the operation that performs it.
///
/// Everything below is a call into code that already existed and already
/// ran; what the engine adds is that it now runs from a queue, under a retry
/// policy, with its status told truthfully.
fn dispatch(
    app: &tauri::AppHandle,
    storage: &Arc<genesis_block_native::Storage>,
    job: &JobRow,
) -> Result<(), JobFailure> {
    if let Some(outcome) = dispatch_without_recording(job) {
        return outcome;
    }
    let Some(recording_id) = job.recording_id.as_deref() else {
        return Err(JobFailure::permanent(
            "missing_recording",
            format!("{} has no recording in its input refs", job.kind.as_str()),
        ));
    };

    match job.kind {
        JobKind::SummaryGenerate => {
            let names = confirmed_names_for_job(app, storage, job, recording_id);
            if names.is_some() {
                // A named summary is a file the user asked for from the
                // review surface; it is reported on the job, not pushed into
                // the live summary panel, which shows the anonymous rows.
                return crate::meeting_intel::summarize_and_export_named(
                    storage,
                    &job.project_id,
                    recording_id,
                    names.as_ref(),
                )
                .and_then(|export_path| {
                    genesis_adapter::commit_rows(
                        storage,
                        vec![genesis_adapter::upsert(
                            "job_events",
                            serde_json::json!({
                                "id": Uuid::new_v4().to_string(), "job_id": job.id,
                                "status": "running",
                                "message": format!("เขียนสรุปแบบใช้ชื่อบุคคล: {export_path}"),
                                "created_at": now(),
                            }),
                        )],
                    )
                })
                .map_err(|error| classify(&error));
            }
            crate::meeting_intel::summarize_and_export_named(
                storage,
                &job.project_id,
                recording_id,
                None,
            )
            .map(|export_path| {
                // The live panel listens on `live-summary`, and that
                // contract predates the engine. Keeping it means ending a
                // meeting still lights up the same UI, whether the
                // summary ran on the first attempt or the third.
                let _ = app.emit(
                    "live-summary",
                    serde_json::json!({
                        "recordingId": recording_id,
                        "state": "ready",
                        "detail": serde_json::Value::Null,
                        "exportPath": export_path,
                    }),
                );
            })
            .map_err(|error| {
                let _ = app.emit(
                    "live-summary",
                    serde_json::json!({
                        "recordingId": recording_id,
                        "state": "failed",
                        "detail": error.clone(),
                        "exportPath": serde_json::Value::Null,
                    }),
                );
                classify(&error)
            })
        }
        JobKind::GraphBuild => {
            let label = crate::graph_build::meeting_label(storage, &job.project_id, recording_id);
            crate::graph_build::run_graph_build(
                storage,
                &job.project_id,
                recording_id,
                &label,
                &job.id,
            )
            .map_err(|error| classify(&error))
        }
        JobKind::SpeakerDiarize => {
            let state = app.state::<crate::AppState>();
            let runtime = state.whisper_runtime_clone();
            let data_root = state.data_root.clone();
            let outcome = crate::local_diarization::diarize_recording(
                app,
                storage,
                &runtime,
                &data_root,
                &job.project_id,
                recording_id,
                |_| {},
            );
            if let Some(reason) = outcome.skipped_reason {
                // Every decline here is a state the user has to change —
                // install the dependencies, fetch the model, record some
                // far-side audio. None of them clear by waiting.
                return Err(transcription_failure("diarization_skipped", reason));
            }
            if outcome.turns == 0 {
                // The model ran and heard nobody. Reported as a failure
                // rather than a silent success, because a transcript that
                // still says "อีกฝ่าย" everywhere looks identical to one
                // that was never diarized.
                return Err(JobFailure::permanent(
                    "no_speakers_found",
                    "แยกเสียงผู้พูดแล้วแต่ไม่พบผู้พูดในเสียงฝั่งอีกฝ่าย".to_string(),
                ));
            }
            Ok(())
        }
        JobKind::ExportRender => {
            let recording = genesis_adapter::capture(storage, recording_id)
                .map_err(|reason| JobFailure::permanent("export_source_invalid", reason))?;
            if matches!(
                recording.source.as_str(),
                "routed_endpoint" | "routed_endpoint_pending"
            ) {
                let state = app.state::<crate::AppState>();
                if !std::sync::Arc::ptr_eq(storage, &state.genesis) {
                    return Err(JobFailure::permanent(
                        "export_store_mismatch",
                        "Export storage owner changed",
                    ));
                }
                let audio = crate::audio_export::render_routed_source_audio_channels(
                    &state.genesis,
                    &state.data_root,
                    &job.project_id,
                    recording_id,
                )
                .map_err(|reason| JobFailure::permanent("routed_export_failed", reason))?;
                note_export_disk_space(storage, &job.id, &audio);
                genesis_adapter::commit_rows(storage, vec![genesis_adapter::upsert(
                    "job_events", serde_json::json!({
                        "id": Uuid::new_v4().to_string(), "job_id": job.id,
                        "status": "running",
                        "message": format!("ส่งออกเสียงแยกตามแหล่งที่มา {} ไฟล์ · ยังไม่ได้ส่งออกคำบรรยายสำหรับการบันทึกแบบแยกแหล่งเสียง", audio.len()),
                        "created_at": now(),
                    }),
                )]).map_err(|reason| JobFailure::permanent("export_event_failed", reason))?;
                return Ok(());
            }
            let names = confirmed_names_for_job(app, storage, job, recording_id);
            crate::transcript_export::render_subtitles_named(
                storage,
                &job.project_id,
                recording_id,
                names.as_ref(),
            )
            .and_then(|export| {
                let runtime = app.state::<crate::AppState>().whisper_runtime_clone();
                let audio = crate::audio_export::render_source_audio_channels(
                    storage,
                    &runtime,
                    &job.project_id,
                    recording_id,
                )?;
                note_export_disk_space(storage, &job.id, &audio);
                let audio_detail = audio
                    .iter()
                    .map(|audio| format!(" และ {} {}", audio.kind, audio.file_path))
                    .collect::<String>();
                // `write_attempt` rewrites `output_refs_json` to `[]` on
                // every status change, so the paths are recorded where
                // they survive: `export_artifacts` (written by the
                // renderer) and this event, which is the job's own trail.
                genesis_adapter::commit_rows(
                    storage,
                    vec![genesis_adapter::upsert(
                        "job_events",
                        serde_json::json!({
                            "id": Uuid::new_v4().to_string(), "job_id": job.id,
                            "status": "running",
                            "message": format!(
                                "เขียนซับไตเติล {} ท่อน: {} และ {} · ข้อความถอดเสียง {} และ {}{}",
                                export.cue_count,
                                export.srt_path,
                                export.vtt_path,
                                export.txt_path,
                                export.json_path,
                                audio_detail,
                            ),
                            "created_at": now(),
                        }),
                    )],
                )
            })
            // Source/codec/custody/publication failures are reported, not
            // silently skipped or auto-retried. After repairing the stated
            // cause, the user may explicitly retry this durable export.
            .map_err(|error| JobFailure::permanent("export_failed", error))
        }
        JobKind::TranscriptRetry => {
            let runtime = app.state::<crate::AppState>().whisper_runtime_clone();
            if job.transcription_mode == TranscriptionMode::Detailed {
                return crate::live_meeting::create_detailed_transcript_draft(
                    storage,
                    &runtime,
                    &job.project_id,
                    recording_id,
                    &job.id,
                )
                .map(|draft| {
                    let _ = genesis_adapter::commit_rows(
                        storage,
                        vec![genesis_adapter::upsert(
                            "job_events",
                            serde_json::json!({
                                "id": Uuid::new_v4().to_string(),
                                "job_id": job.id,
                                "status": "running",
                                "message": format!(
                                    "โหมดละเอียดสร้างข้อเสนอ {} รายการ; {} ช่วงที่จับคู่กับ transcript เดิมไม่ได้จะไม่ถูกเสนอ; transcript เดิมยังไม่เปลี่ยน",
                                    draft.proposals_created,
                                    draft.unmatched_candidate_segments,
                                ),
                                "created_at": now(),
                            }),
                        )],
                    );
                })
                .map_err(|error| transcription_failure("detailed_draft_failed", error));
            }
            let recording = genesis_adapter::capture(storage, recording_id)
                .map_err(|reason| JobFailure::permanent("transcription_source_invalid", reason))?;
            if retry_route(&recording.source) == RetryRoute::Pending {
                return Err(JobFailure::permanent(
                    "routed_transcription_blocked",
                    crate::live_meeting::ROUTED_TRANSCRIPTION_BLOCKED_REASON,
                ));
            }
            if retry_route(&recording.source) == RetryRoute::Routed {
                let state = app.state::<crate::AppState>();
                if !Arc::ptr_eq(storage, &state.genesis) {
                    return Err(JobFailure::permanent(
                        "routed_transcription_failed",
                        "Routed transcript storage owner changed",
                    ));
                }
                let data_root = state.data_root.clone();
                let language = genesis_adapter::recording_language(storage, recording_id);
                return crate::live_meeting::transcribe_routed_recording(
                    storage,
                    &data_root,
                    &runtime,
                    language.as_deref(),
                    &job.project_id,
                    recording_id,
                    &job.id,
                )
                .map_err(routed_failure);
            }
            // The pass reads the recording's own language from the ledger, so
            // a queued re-run transcribes with the setting the session was
            // captured under rather than re-detecting per chunk.
            let outcome = crate::live_meeting::fill_transcript_gaps(
                app,
                storage,
                &runtime,
                &job.project_id,
                recording_id,
            );
            if let Some(reason) = outcome.skipped_reason {
                // The pass declined to run at all — a saturated segment
                // table, a missing recording. None of those clear on their
                // own, so this is terminal.
                return Err(transcription_failure("gap_fill_skipped", reason));
            }
            if outcome.still_missing > 0 {
                // Safe to retry precisely because the pass recomputes which
                // chunks are missing, so the chunks it already transcribed
                // are not transcribed twice.
                return Err(JobFailure::transient(
                    "gap_fill_incomplete",
                    format!(
                        "ถอดเสียงได้ {} จาก {} ส่วน — ยังขาดอีก {}",
                        outcome.chunks_transcribed,
                        outcome.chunks_missing_transcript,
                        outcome.still_missing
                    ),
                ));
            }
            Ok(())
        }
        // Handled by `dispatch_without_recording`; kept explicit so a new
        // recording-free kind cannot fall through to a recording handler.
        JobKind::VoiceIdentityEnroll => Err(JobFailure::permanent(
            MODEL_NOT_SELECTED,
            "voice.identity.enroll has no worker in this build",
        )),
    }
}

fn emit(app: &tauri::AppHandle, job: &JobRow, status: &str, progress: i64, detail: Option<String>) {
    let _ = app.emit(
        "job-update",
        JobEvent {
            job_id: job.id.clone(),
            project_id: job.project_id.clone(),
            job_type: job.kind.as_str().to_string(),
            recording_id: job.recording_id.clone(),
            status: status.to_string(),
            progress,
            attempt_no: job.attempt_no,
            detail,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_dispatch_selects_routed_or_legacy_and_preserves_failure_codes() {
        assert_eq!(retry_route("routed_endpoint"), RetryRoute::Routed);
        assert_eq!(retry_route("routed_endpoint_pending"), RetryRoute::Pending);
        assert_eq!(retry_route("microphone"), RetryRoute::Legacy);
        assert_eq!(
            routed_failure(crate::live_meeting::RoutedTranscriptionError::Revoked).code,
            "routed_transcription_revoked"
        );
        let failure = routed_failure(crate::live_meeting::RoutedTranscriptionError::Failed(
            "worker error".into(),
        ));
        assert_eq!(failure.code, "routed_transcription_failed");
        assert_eq!(failure.message, "worker error");
        for fallback in ["detailed_draft_failed", "diarization_skipped"] {
            let failure = transcription_failure(
                fallback,
                crate::routed_media_access::ROUTED_TRANSCRIPTION_UNAVAILABLE_REASON.into(),
            );
            assert_eq!(failure.code, "routed_transcription_unavailable");
        }
    }

    fn resolved(label: &str) -> genesis_adapter::ResolvedName {
        genesis_adapter::ResolvedName {
            label: label.to_string(),
            source: genesis_adapter::RESOLVED_NAME_SOURCE.to_string(),
            link_revision: 2,
        }
    }

    type ResolvedMap = std::collections::HashMap<String, genesis_adapter::ResolvedName>;

    fn resolver_returning(
        calls: &std::cell::Cell<u32>,
    ) -> impl FnOnce(&&str) -> Result<ResolvedMap, String> + '_ {
        move |_| {
            calls.set(calls.get() + 1);
            Ok(ResolvedMap::from([("s:0".to_string(), resolved("Alice"))]))
        }
    }

    #[test]
    fn flagged_job_with_an_unlocked_session_uses_the_person_name() {
        let calls = std::cell::Cell::new(0);
        let session = "unlocked";
        let names = confirmed_name_overrides(true, Some(&session), resolver_returning(&calls));
        assert_eq!(names.get("s:0").map(String::as_str), Some("Alice"));
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn flagged_job_with_a_locked_session_keeps_the_original_names() {
        let calls = std::cell::Cell::new(0);
        let names = confirmed_name_overrides::<&str>(true, None, resolver_returning(&calls));
        assert!(names.is_empty());
        assert_eq!(calls.get(), 0, "the resolver must not run while locked");
    }

    #[test]
    fn unflagged_job_keeps_the_original_names_even_when_unlocked() {
        let calls = std::cell::Cell::new(0);
        let session = "unlocked";
        let names = confirmed_name_overrides(false, Some(&session), resolver_returning(&calls));
        assert!(names.is_empty());
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn a_failing_resolver_falls_back_to_the_original_names() {
        let session = "unlocked";
        let names = confirmed_name_overrides(true, Some(&session), |_: &&str| {
            Err("LOCAL_OWNER_LOCKED".to_string())
        });
        assert!(names.is_empty());
    }

    #[test]
    fn the_confirmed_names_flag_is_per_job_and_not_persisted() {
        let path = std::env::temp_dir().join(format!("fung-job-names-{}", Uuid::new_v4()));
        let storage = Arc::new(
            genesis_block_native::Storage::open(genesis_block_native::OpenOptions {
                path: path.display().to_string(),
                page_cache_mb: Some(16),
                read_only: Some(false),
                vector_dim: Some(4),
                retention: None,
            })
            .unwrap(),
        );
        genesis_adapter::install(&storage).unwrap();
        genesis_adapter::commit_rows(
            &storage,
            genesis_adapter::ensure_project_mutations("p1", "/tmp/p1", "2026-12-01T00:00:00Z"),
        )
        .unwrap();
        let engine = JobEngine::new(Arc::clone(&storage));
        let enqueue = |named: bool| {
            engine
                .enqueue_with_options(
                    JobKind::SummaryGenerate,
                    "p1",
                    Some("r1"),
                    TranscriptionMode::General,
                    named,
                )
                .unwrap()
        };

        // Named and anonymous requests never share a job.
        let anonymous = enqueue(false);
        let named = enqueue(true);
        assert_ne!(anonymous, named);
        assert!(!engine.wants_confirmed_names(&anonymous));
        assert!(engine.wants_confirmed_names(&named));
        // Each still deduplicates onto its own kind.
        assert_eq!(enqueue(false), anonymous);
        assert_eq!(enqueue(true), named);

        // A named request does not attach to a job that is already running;
        // an anonymous one still does.
        crate::set_job_status(&storage, &named, "running", Some(0), None).unwrap();
        crate::set_job_status(&storage, &anonymous, "running", Some(0), None).unwrap();
        let queued_behind = enqueue(true);
        assert_ne!(queued_behind, named);
        assert!(engine.wants_confirmed_names(&queued_behind));
        assert_eq!(enqueue(false), anonymous);

        // Only the two kinds that render speaker names accept the flag.
        assert!(engine
            .enqueue_with_options(
                JobKind::GraphBuild,
                "p1",
                Some("r1"),
                TranscriptionMode::General,
                true,
            )
            .is_err());

        // Cancelling a queued job drops its flag with it.
        assert_eq!(engine.cancel(&queued_behind), CancelOutcome::Cancelled);
        assert!(!engine.wants_confirmed_names(&queued_behind));

        // The naming flag is reserved before the row is visible: an anonymous
        // enqueue that runs while a named job's row is being committed (the
        // auto summary at meeting end, say) does not adopt that job.
        let racing = Uuid::new_v4().to_string();
        let mut raced = None;
        engine
            .commit_new_job(&racing, true, || {
                genesis_adapter::commit_rows(
                    &storage,
                    vec![genesis_adapter::upsert(
                        "jobs",
                        serde_json::json!({
                            "id": racing, "project_id": "p1", "type": "summary.generate",
                            "status": "queued", "progress": 0,
                            "input_refs_json": ["r2"], "output_refs_json": [],
                            "provider_id": null, "error_code": null, "error_message": null,
                            "attempt_no": 1, "started_at": null, "finished_at": null,
                            "created_at": "2026-12-01T00:00:00Z",
                            "updated_at": "2026-12-01T00:00:00Z",
                        }),
                    )],
                )?;
                raced = Some(engine.enqueue_with_options(
                    JobKind::SummaryGenerate,
                    "p1",
                    Some("r2"),
                    TranscriptionMode::General,
                    false,
                )?);
                Ok(())
            })
            .unwrap();
        let raced = raced.unwrap();
        assert_ne!(raced, racing);
        assert!(engine.wants_confirmed_names(&racing));
        assert!(!engine.wants_confirmed_names(&raced));

        // A failed commit releases the reservation and schedules nothing.
        let depth = engine.queue_depth();
        assert!(engine
            .commit_new_job("job-never-written", true, || Err("boom".to_string()))
            .is_err());
        assert!(!engine.wants_confirmed_names("job-never-written"));
        assert_eq!(engine.queue_depth(), depth);

        // A restart builds a fresh engine over the same storage: the flag is gone.
        let restarted = JobEngine::new(Arc::clone(&storage));
        assert!(!restarted.wants_confirmed_names(&named));
        drop(engine);
        drop(restarted);
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn only_kinds_with_a_handler_parse() {
        assert_eq!(
            JobKind::parse("summary.generate"),
            Some(JobKind::SummaryGenerate)
        );
        assert_eq!(JobKind::parse(" graph.build "), Some(JobKind::GraphBuild));
        // Every one of these was a button that filed a row nothing ran.
        for inert in [
            "capture.marker",
            "speakers.lock",
            "review.evidence",
            "summary.recap",
            "summary.compare",
            "summary.intent",
            "summary.actions",
            "export.queue",
            "archive.project",
        ] {
            assert_eq!(JobKind::parse(inert), None, "{inert} must not be runnable");
        }
    }

    #[test]
    fn detailed_transcription_is_an_explicit_mode_of_the_existing_job_kind() {
        assert_eq!(
            parse_job_request(" transcript.detailed "),
            Ok((JobKind::TranscriptRetry, TranscriptionMode::Detailed))
        );
        assert_eq!(
            parse_job_request("transcript.retry"),
            Ok((JobKind::TranscriptRetry, TranscriptionMode::General))
        );
        assert!(parse_job_request("transcript.unknown").is_err());

        let row = serde_json::json!({
            "jobs.id": "detailed-1",
            "jobs.project_id": "project-1",
            "jobs.type": "transcript.retry",
            "jobs.status": "queued",
            "jobs.attempt_no": 1,
            "jobs.input_refs_json": ["recording-1", "transcription-mode:detailed"],
            "jobs.created_at": "2026-09-26T00:00:00Z",
        });
        let parsed = job_row_from(&row).expect("detailed job row parses");
        assert_eq!(parsed.recording_id.as_deref(), Some("recording-1"));
        assert_eq!(parsed.transcription_mode, TranscriptionMode::Detailed);
    }

    #[test]
    fn job_types_that_still_run_their_own_threads_stay_with_recovery() {
        // The partition matters in both directions. `recovery` terminalises
        // every non-terminal job whose type the engine does not claim; if
        // one of these ever parsed here, the engine would adopt a job with
        // no handler and it would spin forever. If an engine type were
        // *missing* from `JobKind`, recovery would kill queued work at
        // startup — the exact behaviour the durable queue replaces.
        for hand_rolled in ["zoom.import", "recording.capture", "transcript.transcribe"] {
            assert_eq!(
                JobKind::parse(hand_rolled),
                None,
                "{hand_rolled} is still driven by its own thread"
            );
        }
    }

    #[test]
    fn kind_strings_round_trip() {
        for kind in [
            JobKind::SummaryGenerate,
            JobKind::TranscriptRetry,
            JobKind::GraphBuild,
        ] {
            assert_eq!(JobKind::parse(kind.as_str()), Some(kind));
        }
    }

    #[test]
    fn unknown_failures_are_not_retried() {
        let failure = classify("ยังไม่มี transcript ของเซสชันนี้");
        assert!(
            !failure.retryable,
            "an unrecognised failure must not be retried"
        );
    }

    #[test]
    fn routed_transcription_unavailability_is_a_permanent_user_facing_failure() {
        let failure = transcription_failure(
            "gap_fill_skipped",
            crate::routed_media_access::ROUTED_TRANSCRIPTION_UNAVAILABLE_REASON.to_string(),
        );
        assert_eq!(
            failure.code,
            crate::routed_media_access::ROUTED_TRANSCRIPTION_UNAVAILABLE_CODE
        );
        assert_eq!(
            failure.message,
            crate::routed_media_access::ROUTED_TRANSCRIPTION_UNAVAILABLE_REASON
        );
        assert!(!failure.retryable);
        assert_eq!(
            next_step(Err(failure), 1, false),
            NextStep::Fail(transcription_failure(
                "gap_fill_skipped",
                crate::routed_media_access::ROUTED_TRANSCRIPTION_UNAVAILABLE_REASON.to_string(),
            ))
        );
    }

    #[test]
    fn provider_outages_are_retried() {
        for message in [
            "LLM endpoint unreachable at http://127.0.0.1:11434: connection refused",
            "LLM endpoint timed out at http://127.0.0.1:11434",
            "LLM endpoint returned 503 Service Unavailable",
        ] {
            assert!(classify(message).retryable, "{message} must be retryable");
        }
    }

    #[test]
    fn cloud_admission_marker_overrides_a_local_transport_marker() {
        let admission = format!(
            "{}cloud_disabled: local LLM endpoint unreachable",
            crate::cloud_executor::CLOUD_ADMISSION_NON_RETRYABLE_PREFIX
        );
        let failure = classify(&admission);
        assert_eq!(failure.code, "cloud_admission_blocked");
        assert!(!failure.retryable);
        assert!(matches!(
            next_step(Err(failure), 1, false),
            NextStep::Fail(_)
        ));

        assert!(classify("LLM endpoint unreachable at 127.0.0.1").retryable);
    }

    #[test]
    fn backoff_doubles_then_stops_growing() {
        assert_eq!(backoff_for(1), BASE_BACKOFF);
        assert_eq!(backoff_for(2), BASE_BACKOFF * 2);
        assert_eq!(backoff_for(3), BASE_BACKOFF * 4);
        assert_eq!(backoff_for(99), MAX_BACKOFF);
    }

    #[test]
    fn a_retryable_failure_retries_until_attempts_run_out() {
        let failure = JobFailure::transient("provider_unavailable", "endpoint down");
        assert!(matches!(
            next_step(Err(failure.clone()), 1, false),
            NextStep::Retry { attempt_no: 2, .. }
        ));
        assert!(matches!(
            next_step(Err(failure.clone()), MAX_ATTEMPTS, false),
            NextStep::Fail(_)
        ));
    }

    #[test]
    fn a_permanent_failure_is_not_retried_even_on_the_first_attempt() {
        let failure = JobFailure::permanent("job_failed", "no transcript");
        assert!(matches!(
            next_step(Err(failure), 1, false),
            NextStep::Fail(_)
        ));
    }

    #[test]
    fn work_that_finished_is_reported_as_done_even_if_cancel_arrived_late() {
        // The output exists. Calling it cancelled would tell the user their
        // summary was not written when it was.
        assert_eq!(next_step(Ok(()), 1, true), NextStep::Complete);
    }

    #[test]
    fn a_cancelled_job_that_failed_is_cancelled_not_retried() {
        let failure = JobFailure::transient("provider_unavailable", "endpoint down");
        assert_eq!(next_step(Err(failure), 1, true), NextStep::Cancelled);
    }

    #[test]
    fn schedule_refuses_to_hold_the_same_job_twice() {
        let mut schedule = Schedule::default();
        let at = Instant::now();
        assert!(schedule.insert("job-a".into(), at));
        assert!(!schedule.insert("job-a".into(), at));
        assert_eq!(schedule.len(), 1);
    }

    #[test]
    fn schedule_withholds_a_job_until_its_backoff_expires() {
        let mut schedule = Schedule::default();
        let at = Instant::now();
        schedule.insert("job-a".into(), at + Duration::from_secs(30));
        assert_eq!(schedule.take_ready(at), None);
        assert_eq!(
            schedule.next_wait(at),
            Some(Duration::from_secs(30)),
            "the worker must park until the retry is due, not spin"
        );
        assert_eq!(
            schedule.take_ready(at + Duration::from_secs(30)),
            Some("job-a".to_string())
        );
    }

    #[test]
    fn the_job_ready_longest_runs_first() {
        let mut schedule = Schedule::default();
        let at = Instant::now();
        // Inserted last, but ready first: a job whose backoff already
        // expired must not queue behind one that is still waiting.
        schedule.insert("waiting".into(), at + Duration::from_secs(60));
        schedule.insert("ready-recently".into(), at - Duration::from_secs(1));
        schedule.insert("ready-longest".into(), at - Duration::from_secs(90));
        assert_eq!(schedule.take_ready(at), Some("ready-longest".to_string()));
        assert_eq!(schedule.take_ready(at), Some("ready-recently".to_string()));
        assert_eq!(schedule.take_ready(at), None);
    }

    #[test]
    fn cancelling_removes_a_queued_job_from_the_schedule() {
        let mut schedule = Schedule::default();
        let at = Instant::now();
        schedule.insert("job-a".into(), at);
        assert!(schedule.remove("job-a"));
        assert!(!schedule.contains("job-a"));
        assert!(!schedule.remove("job-a"), "a second cancel is a no-op");
    }

    #[test]
    fn an_empty_schedule_asks_the_worker_to_park() {
        let schedule = Schedule::default();
        assert_eq!(schedule.next_wait(Instant::now()), None);
    }

    #[test]
    fn input_refs_are_read_from_arrays_and_from_encoded_strings() {
        assert_eq!(
            first_input_ref(Some(&serde_json::json!(["rec-1"]))),
            Some("rec-1".to_string())
        );
        assert_eq!(
            first_input_ref(Some(&serde_json::json!("[\"rec-2\"]"))),
            Some("rec-2".to_string())
        );
        assert_eq!(first_input_ref(Some(&serde_json::json!([]))), None);
        assert_eq!(first_input_ref(None), None);
    }

    #[test]
    fn a_row_of_an_unhandled_type_is_not_adopted() {
        // archive.project rows exist in ledgers written before the engine.
        // Adopting one would put a job in the queue with nothing to run it.
        let row = serde_json::json!({
            "jobs.id": "job-1",
            "jobs.project_id": "proj-1",
            "jobs.type": "archive.project",
            "jobs.status": "queued",
            "jobs.attempt_no": 1,
            "jobs.input_refs_json": ["rec-1"],
            "jobs.created_at": "2026-01-01T00:00:00Z",
        });
        assert_eq!(job_row_from(&row), None);
    }

    #[test]
    fn a_runnable_row_carries_its_recording_through() {
        let row = serde_json::json!({
            "jobs.id": "job-1",
            "jobs.project_id": "proj-1",
            "jobs.type": "summary.generate",
            "jobs.status": "running",
            "jobs.attempt_no": 2,
            "jobs.input_refs_json": ["rec-1"],
            "jobs.created_at": "2026-01-01T00:00:00Z",
        });
        let job = job_row_from(&row).expect("summary.generate must be runnable");
        assert_eq!(job.kind, JobKind::SummaryGenerate);
        assert_eq!(job.attempt_no, 2);
        assert_eq!(job.recording_id.as_deref(), Some("rec-1"));
        assert_eq!(job.created_at, "2026-01-01T00:00:00Z");
    }

    fn stored_row(kind: &str, refs: serde_json::Value) -> serde_json::Value {
        serde_json::json!({
            "jobs.id": "job-1",
            "jobs.project_id": "p1",
            "jobs.type": kind,
            "jobs.status": "queued",
            "jobs.attempt_no": 1,
            "jobs.input_refs_json": refs,
            "jobs.created_at": "2026-01-01T00:00:00Z",
        })
    }

    /// Rows of the five pre-P3 kinds, written the way existing ledgers hold
    /// them (array or JSON-string refs, with and without the mode slot),
    /// parse exactly as before: same kind, recording, mode, and no
    /// enrollment subject.
    #[test]
    fn legacy_job_rows_parse_unchanged() {
        let cases = [
            (
                "summary.generate",
                serde_json::json!(["rec-1"]),
                JobKind::SummaryGenerate,
                TranscriptionMode::General,
            ),
            (
                "transcript.retry",
                serde_json::json!(["rec-1"]),
                JobKind::TranscriptRetry,
                TranscriptionMode::General,
            ),
            (
                "transcript.retry",
                serde_json::json!(["rec-1", "transcription-mode:detailed"]),
                JobKind::TranscriptRetry,
                TranscriptionMode::Detailed,
            ),
            (
                "graph.build",
                serde_json::json!("[\"rec-1\"]"),
                JobKind::GraphBuild,
                TranscriptionMode::General,
            ),
            (
                "speakers.diarize",
                serde_json::json!(["rec-1"]),
                JobKind::SpeakerDiarize,
                TranscriptionMode::General,
            ),
            (
                "export.render",
                serde_json::json!(["rec-1"]),
                JobKind::ExportRender,
                TranscriptionMode::General,
            ),
        ];
        for (kind, refs, expected_kind, expected_mode) in cases {
            let row = job_row_from(&stored_row(kind, refs.clone())).unwrap();
            assert_eq!(row.kind, expected_kind);
            assert_eq!(row.kind.as_str(), kind);
            assert_eq!(row.transcription_mode, expected_mode);
            assert_eq!(row.recording_id.as_deref(), Some("rec-1"));
            assert_eq!(row.enrollment_id, None);
            assert_eq!(first_input_ref(Some(&refs)).as_deref(), Some("rec-1"));
            assert!(row.kind.requires_recording());
        }
        // Slot 1 is still reserved for the transcription mode.
        assert!(job_row_from(&stored_row(
            "summary.generate",
            serde_json::json!(["rec-1", "transcription-mode:detailed"])
        ))
        .is_none());
        // The user-facing set is unchanged; the internal kind is not offered.
        assert_eq!(
            JobKind::ALL.map(JobKind::as_str),
            [
                "summary.generate",
                "transcript.retry",
                "graph.build",
                "speakers.diarize",
                "export.render"
            ]
        );
        assert_eq!(JobKind::parse("voice.identity.enroll"), None);
        assert!(parse_job_request("voice.identity.enroll").is_err());
        // A legacy kind can never carry an enrollment subject.
        assert!(job_row_from(&stored_row(
            "summary.generate",
            serde_json::json!(["enrollment:abc"])
        ))
        .is_none());
    }

    #[test]
    fn enroll_job_without_recording() {
        let path = std::env::temp_dir().join(format!("fung-job-voice-{}", Uuid::new_v4()));
        let storage = Arc::new(
            genesis_block_native::Storage::open(genesis_block_native::OpenOptions {
                path: path.display().to_string(),
                page_cache_mb: Some(16),
                read_only: Some(false),
                vector_dim: Some(4),
                retention: None,
            })
            .unwrap(),
        );
        genesis_adapter::install(&storage).unwrap();
        genesis_adapter::commit_rows(
            &storage,
            genesis_adapter::ensure_project_mutations("p1", "/tmp/p1", "2026-12-03T00:00:00Z"),
        )
        .unwrap();
        let engine = JobEngine::new(Arc::clone(&storage));
        assert!(!JobKind::VoiceIdentityEnroll.requires_recording());
        // The generic paths refuse the internal kind.
        assert!(engine
            .enqueue(JobKind::VoiceIdentityEnroll, "p1", None)
            .is_err());
        let id = engine.enqueue_voice_enrollment("p1", "session-1").unwrap();
        assert_eq!(
            engine.enqueue_voice_enrollment("p1", "session-1").unwrap(),
            id
        );
        let job = engine.load(&id).unwrap().unwrap();
        assert_eq!(job.kind, JobKind::VoiceIdentityEnroll);
        assert_eq!(job.recording_id, None);
        assert_eq!(job.enrollment_id.as_deref(), Some("session-1"));
        let stored = genesis_adapter::query(
            &storage,
            "jobs",
            &["type", "input_refs_json"],
            vec![genesis_adapter::eq("jobs", "id", serde_json::json!(&id))],
            1,
        )
        .unwrap();
        assert_eq!(stored[0]["jobs.type"], "voice.identity.enroll");
        assert_eq!(
            stored[0]["jobs.input_refs_json"],
            serde_json::json!(["enrollment:session-1"])
        );
        // first_input_ref never hands the enrollment subject out as a recording.
        assert_eq!(
            first_input_ref(Some(&stored[0]["jobs.input_refs_json"])),
            None
        );
        // A retry rewrite keeps the enrollment subject in slot 0.
        engine.write_attempt(&job, "queued", 2, None).unwrap();
        let retried = engine.load(&id).unwrap().unwrap();
        assert_eq!(retried.enrollment_id.as_deref(), Some("session-1"));
        assert_eq!(retried.attempt_no, 2);
        // Without a worker the job fails cleanly, before any recording handler.
        let failure = dispatch_without_recording(&job).unwrap().unwrap_err();
        assert_eq!(failure.code, MODEL_NOT_SELECTED);
        assert!(!failure.retryable);
        assert_eq!(
            next_step(Err(failure.clone()), 1, false),
            NextStep::Fail(failure)
        );
        // Startup recovery leaves it to the engine.
        assert!(JobKind::parse_stored("voice.identity.enroll").is_some());
        // Revoke and cancel reach it through the enrollment id.
        assert_eq!(
            engine.cancel_voice_enrollment("session-1"),
            vec![CancelOutcome::Cancelled]
        );
        drop(engine);
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn a_bounded_join_returns_promptly_for_a_finished_thread() {
        let handle = std::thread::spawn(|| {});
        let started = Instant::now();
        assert_eq!(
            join_within(handle, Duration::from_secs(5)),
            JoinOutcome::Joined
        );
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_bounded_join_gives_up_on_a_busy_thread_at_the_deadline() {
        let (release, wait) = std::sync::mpsc::channel::<()>();
        let handle = std::thread::spawn(move || {
            let _ = wait.recv();
        });
        let started = Instant::now();
        assert_eq!(
            join_within(handle, Duration::from_millis(80)),
            JoinOutcome::TimedOut
        );
        let waited = started.elapsed();
        assert!(
            waited >= Duration::from_millis(80),
            "returned early: {waited:?}"
        );
        assert!(
            waited < Duration::from_secs(5),
            "overran the bound: {waited:?}"
        );
        let _ = release.send(());
    }

    #[test]
    fn a_bounded_join_reports_a_panicked_thread() {
        let handle = std::thread::spawn(|| panic!("handler panicked"));
        assert_eq!(
            join_within(handle, Duration::from_secs(5)),
            JoinOutcome::Panicked
        );
    }

    fn engine_without_worker() -> (std::path::PathBuf, JobEngine) {
        let path = std::env::temp_dir().join(format!("fung-job-exit-{}", Uuid::new_v4()));
        let storage = Arc::new(
            genesis_block_native::Storage::open(genesis_block_native::OpenOptions {
                path: path.display().to_string(),
                page_cache_mb: Some(16),
                read_only: Some(false),
                vector_dim: Some(4),
                retention: None,
            })
            .unwrap(),
        );
        genesis_adapter::install(&storage).unwrap();
        (path, JobEngine::new(storage))
    }

    #[test]
    fn stopping_work_reports_the_running_job_and_blocks_new_work() {
        let (path, engine) = engine_without_worker();
        assert_eq!(
            engine.stop_accepting_work(),
            None,
            "an idle engine has nothing to wait for"
        );
        assert!(engine.inner.state.lock().unwrap().shutdown);

        let (release, wait) = std::sync::mpsc::channel::<()>();
        *engine.inner.worker.lock().unwrap() = Some(std::thread::spawn(move || {
            let _ = wait.recv();
        }));
        engine.inner.state.lock().unwrap().running = Some("job-1".into());
        assert_eq!(engine.running_job_id().as_deref(), Some("job-1"));
        assert_eq!(engine.stop_accepting_work().as_deref(), Some("job-1"));
        assert_eq!(
            engine.job_label("job-1"),
            "งานเบื้องหลัง",
            "an unreadable row keeps a label"
        );
        let _ = release.send(());
        drop(engine);
        let _ = std::fs::remove_dir_all(path);
    }

    /// The close waiter closes again once the worker exits. That second
    /// close must not be held, even if the handler panicked mid-job.
    #[test]
    fn a_close_after_the_worker_finished_is_not_held_even_after_a_panic() {
        let (path, engine) = engine_without_worker();
        let worker_engine = engine.clone();
        *engine.inner.worker.lock().unwrap() = Some(std::thread::spawn(move || {
            worker_engine.inner.state.lock().unwrap().running = Some("job-1".into());
            let _guard = RunningJobGuard {
                engine: &worker_engine,
                job_id: "job-1".into(),
            };
            panic!("handler panicked");
        }));
        while !engine.worker_finished() {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            engine.running_job_id(),
            None,
            "the guard clears the mark on panic"
        );
        assert_eq!(engine.stop_accepting_work(), None);

        // Even a stale mark (no guard ran) cannot hold a close once the
        // worker thread is gone.
        engine.inner.state.lock().unwrap().running = Some("stale".into());
        assert_eq!(
            crate::main_close_decision(false, engine.stop_accepting_work().is_some()),
            crate::MainCloseDecision::Close
        );
        drop(engine);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn the_running_guard_clears_the_mark_when_a_job_returns() {
        let (path, engine) = engine_without_worker();
        {
            let mut state = engine.inner.state.lock().unwrap();
            state.running = Some("job-1".into());
            state.cancelling.insert("job-1".into());
        }
        drop(RunningJobGuard {
            engine: &engine,
            job_id: "job-1".into(),
        });
        {
            let state = engine.inner.state.lock().unwrap();
            assert_eq!(state.running, None);
            assert!(!state.cancelling.contains("job-1"));
        }
        drop(engine);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn a_bounded_shutdown_returns_false_while_the_worker_is_busy() {
        let (path, engine) = engine_without_worker();
        assert!(
            engine.worker_finished(),
            "no worker means nothing to wait for"
        );
        assert!(engine.shutdown_and_wait_within(Some(Duration::from_millis(10))));

        let (release, wait) = std::sync::mpsc::channel::<()>();
        *engine.inner.worker.lock().unwrap() = Some(std::thread::spawn(move || {
            let _ = wait.recv();
        }));
        assert!(!engine.worker_finished());
        let started = Instant::now();
        assert!(!engine.shutdown_and_wait_within(Some(Duration::from_millis(80))));
        assert!(started.elapsed() < Duration::from_secs(5));
        let _ = release.send(());

        *engine.inner.worker.lock().unwrap() = Some(std::thread::spawn(|| {}));
        assert!(engine.shutdown_and_wait_within(Some(Duration::from_secs(5))));
        drop(engine);
        let _ = std::fs::remove_dir_all(path);
    }
}
