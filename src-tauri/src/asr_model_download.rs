//! In-app download of speech-recognition models (Whisper turbo, OpenThai Edge).
//!
//! Spec: docs/specs/2026-12-08-asr-model-download-spec.md (candidate; owner
//! answers Q1 to Q6 are recorded there, the spec is not formally approved).
//!
//! Nothing here runs on its own. A download starts only from the command the
//! user triggers after a consent dialog; the app never downloads at start-up.
//! Every file is pinned by size and SHA-256 in the catalogue and is deleted if
//! it does not match. The request carries only the file URL and a
//! `FUNG/<version>` user agent: no recording, transcript, account or device id.
//!
//! Both models are pinned to one Hugging Face commit each (`WHISPER_TURBO_BASE`,
//! `OPENTHAI_BASE`); a model with no files is refused with `NotPinned`. The
//! machinery is covered by tests against a local server; a real download from
//! Hugging Face has not been run.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Hosts the catalogue may contact (and be redirected to). Each must also be in
/// the egress register (docs/appendices/E-egress-register.md §1.8). To be
/// re-checked against the real download URLs when the files are pinned.
pub(crate) const ALLOWED_HOSTS: &[&str] = &["huggingface.co", "hf.co"];

const INSTALLED_MARKER: &str = "INSTALLED.json";
/// Free space required on top of the files themselves.
const DISK_MARGIN_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct FileSpec {
    pub(crate) name: String,
    pub(crate) url: String,
    pub(crate) size: u64,
    pub(crate) sha256: String,
}

#[derive(Debug, Clone)]
pub(crate) struct ModelSpec {
    pub(crate) id: &'static str,
    pub(crate) display_name: &'static str,
    pub(crate) needed_for: &'static str,
    pub(crate) licence_name: &'static str,
    pub(crate) licence_url: &'static str,
    /// Empty means "not pinned yet": the model cannot be downloaded.
    pub(crate) files: Vec<FileSpec>,
}

impl ModelSpec {
    pub(crate) fn pinned(&self) -> bool {
        !self.files.is_empty()
    }

    pub(crate) fn total_bytes(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// Identifies exactly what a ready install contains.
    fn lock(&self) -> Vec<(String, String)> {
        self.files
            .iter()
            .map(|file| (file.name.clone(), file.sha256.clone()))
            .collect()
    }
}

/// Hugging Face repository the Whisper turbo files are pinned to, at one commit.
/// The owner was `mobiuslabsgmbh` when the staging script was written; that name
/// now redirects here (checked 2026-12-08 with HEAD requests, no file downloaded).
/// Sizes and SHA-256 were computed from the copy already on the owner's machine
/// and match the sizes and LFS hash the repository reports.
const WHISPER_TURBO_BASE: &str = "https://huggingface.co/dropbox-dash/faster-whisper-large-v3-turbo/resolve/0a363e9161cbc7ed1431c9597a8ceaf0c4f78fcf/";

fn pinned_file(name: &str, size: u64, sha256: &str) -> FileSpec {
    FileSpec {
        name: name.to_string(),
        url: format!("{WHISPER_TURBO_BASE}{name}"),
        size,
        sha256: sha256.to_string(),
    }
}

/// OpenThai Edge (iApp), pinned to one commit. Not gated; checked 2026-12-08 from
/// repository metadata only. The model files live under `onnx/` upstream but are
/// installed flat, so `name` (local) and the URL path differ.
const OPENTHAI_BASE: &str = "https://huggingface.co/iapp/OpenThai2.1-ASR-Edge-20261205/resolve/c4124d6ff6e0df7b82b0199b3098726691b710f6/";

fn openthai_file(remote_path: &str, size: u64, sha256: &str) -> FileSpec {
    let name = remote_path.rsplit('/').next().unwrap_or(remote_path);
    FileSpec {
        name: name.to_string(),
        url: format!("{OPENTHAI_BASE}{remote_path}"),
        size,
        sha256: sha256.to_string(),
    }
}

pub(crate) fn catalogue() -> Vec<ModelSpec> {
    vec![
        ModelSpec {
            id: "large-v3-turbo",
            display_name: "Whisper large-v3-turbo",
            needed_for: "นำเข้าไฟล์เสียง และประชุมสดที่ไม่ใช่ภาษาไทย",
            licence_name: "MIT (CTranslate2 conversion of openai/whisper-large-v3-turbo)",
            licence_url: "https://huggingface.co/dropbox-dash/faster-whisper-large-v3-turbo",
            files: vec![
                pinned_file(
                    "config.json",
                    2263,
                    "b0253ea6c0d3bea6b1e19e91a02acfd3b53f4467362efcb5a3e6b16c9b3a9b7e",
                ),
                pinned_file(
                    "model.bin",
                    1617884929,
                    "e76620f83d5f5b69efd3d87e3dc180c1bd21df9fbebacfd4335e5e1efcc018da",
                ),
                pinned_file(
                    "preprocessor_config.json",
                    340,
                    "7ccc62c6f2765af1f3b46c00c9b5894426835a05021c8b9c01eecb6dfb542711",
                ),
                pinned_file(
                    "tokenizer.json",
                    2710337,
                    "297b13372ac43916285644fb9687add3cc62ee2a1adb60da3dc25cc94c1871fd",
                ),
                pinned_file(
                    "vocabulary.json",
                    1068114,
                    "c69260f2ab26d659b7c398f9a2b2b48ed0df16c3b47d7326782fd9cba71690c1",
                ),
            ],
        },
        ModelSpec {
            id: "openthai-edge",
            display_name: "OpenThai Edge",
            needed_for: "ประชุมสดภาษาไทย",
            licence_name: "OpenThai Community License 1.0",
            licence_url: "https://huggingface.co/iapp/OpenThai2.1-ASR-Edge-20261205",
            files: vec![
                openthai_file(
                    "onnx/encoder.onnx",
                    115_283_854,
                    "8a0ea0e3d1b840b69cbc2feeabbf00e11a7c15ca9acc5928b88788cdaa7917e1",
                ),
                openthai_file(
                    "onnx/decoder_joint.onnx",
                    25_941_828,
                    "e6639872668e2707c9af28f59abca759940e5b5d308972df3fa077d25456c9e2",
                ),
                openthai_file(
                    "onnx/frontend.npz",
                    84_342,
                    "905b756e42cb3209653588a3f2a35e0f54e7382dfc37c81154526c905742020a",
                ),
                openthai_file(
                    "onnx/tokenizer.model",
                    41_929,
                    "c822212df292d1f21ed12733a45e5c6dc646e9cb566026f88f47ec7827b6f3a6",
                ),
                openthai_file(
                    "onnx/meta.json",
                    441,
                    "22a041ce7206149c640053c78f77f450bf4eea01fe0b26c244e3e8d884fa143c",
                ),
                openthai_file(
                    "LICENSE",
                    8_308,
                    "ca77173c071044fa3b827c105e55da74207a28c4ff393795a1e5a908ee993462",
                ),
                openthai_file(
                    "NOTICE",
                    1_430,
                    "259104b007d67cde08eba9b3a18472202083025eb6947d23f5f6f4c00d38d0b8",
                ),
            ],
        },
    ]
}

pub(crate) fn find(id: &str) -> Option<ModelSpec> {
    catalogue().into_iter().find(|spec| spec.id == id)
}

/// Payloads feed `detail()`/`Debug` and logs; some are not read yet.
#[derive(Debug)]
#[allow(dead_code)]
pub(crate) enum DownloadError {
    /// The catalogue has no pinned files for this model yet.
    NotPinned,
    /// URL is not https on an allowed host, or redirected somewhere else.
    HostNotAllowed(String),
    InsufficientDisk {
        needed: u64,
        free: u64,
    },
    Network(String),
    /// The user's proxy or extra-CA setting could not be applied. The text names the
    /// setting only, never a proxy URL (it may hold credentials) or a path.
    NetworkConfig(String),
    /// Size or SHA-256 did not match; the file was deleted.
    Integrity(String),
    Cancelled,
    Io(io::Error),
}

impl From<io::Error> for DownloadError {
    fn from(error: io::Error) -> Self {
        DownloadError::Io(error)
    }
}

impl DownloadError {
    pub(crate) fn code(&self) -> &'static str {
        match self {
            DownloadError::NotPinned => "not_pinned",
            DownloadError::HostNotAllowed(_) => "host_not_allowed",
            DownloadError::InsufficientDisk { .. } => "insufficient_disk",
            DownloadError::Network(_) => "network",
            DownloadError::NetworkConfig(_) => "network_config",
            DownloadError::Integrity(_) => "integrity",
            DownloadError::Cancelled => "cancelled",
            DownloadError::Io(_) => "io",
        }
    }

    /// Plain-language text for the user; contains no path or URL.
    pub(crate) fn detail(&self) -> String {
        match self {
            DownloadError::NotPinned => {
                "โมเดลนี้ยังไม่พร้อมให้ดาวน์โหลดในแอป (ยังไม่ได้ระบุไฟล์และค่าตรวจสอบ)".to_string()
            }
            DownloadError::HostNotAllowed(_) => {
                "แหล่งดาวน์โหลดไม่อยู่ในรายการที่อนุญาต จึงไม่ได้ดาวน์โหลด".to_string()
            }
            DownloadError::InsufficientDisk { needed, free } => format!(
                "พื้นที่ดิสก์ไม่พอ ต้องการประมาณ {} MB แต่เหลือ {} MB",
                needed / 1_048_576,
                free / 1_048_576
            ),
            DownloadError::Network(_) => {
                "การดาวน์โหลดสะดุด ลองใหม่ได้ ระบบจะดาวน์โหลดต่อจากที่ค้างไว้".to_string()
            }
            DownloadError::NetworkConfig(_) => format!(
                "ตั้งค่าพร็อกซีหรือใบรับรองสำหรับดาวน์โหลดไม่ถูกต้อง ตรวจค่า {PROXY_ENV} และ {CA_BUNDLE_ENV} แล้วลองใหม่"
            ),
            DownloadError::Integrity(_) => "ไฟล์ที่ได้ไม่ตรงกับค่าตรวจสอบ จึงลบทิ้งและไม่นำมาใช้".to_string(),
            DownloadError::Cancelled => "ยกเลิกการดาวน์โหลดแล้ว".to_string(),
            DownloadError::Io(_) => "เขียนไฟล์ไม่สำเร็จ ตรวจสอบพื้นที่และสิทธิ์ของโฟลเดอร์".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DownloadProgress {
    pub(crate) done_bytes: u64,
    pub(crate) total_bytes: u64,
    pub(crate) done_files: usize,
    pub(crate) total_files: usize,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ModelState {
    NotInstalled,
    Ready,
    /// No pinned files yet: cannot be downloaded.
    Unpinned,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelStatus {
    pub(crate) id: &'static str,
    pub(crate) display_name: &'static str,
    pub(crate) needed_for: &'static str,
    pub(crate) licence_name: &'static str,
    pub(crate) licence_url: &'static str,
    pub(crate) state: ModelState,
    /// A copy shipped with the installer exists (set by the command layer, which
    /// knows the runtime folder; `status` itself only sees downloads).
    pub(crate) bundled: bool,
    pub(crate) total_bytes: u64,
    pub(crate) file_names: Vec<String>,
}

pub(crate) fn models_root(data_root: &Path) -> PathBuf {
    data_root.join("models")
}

pub(crate) fn model_dir(data_root: &Path, id: &str) -> PathBuf {
    models_root(data_root).join(id)
}

fn staging_dir(data_root: &Path, id: &str) -> PathBuf {
    models_root(data_root).join(format!(".{id}.staging"))
}

/// True when the folder holds a finished install of exactly this catalogue lock.
pub(crate) fn installed(data_root: &Path, spec: &ModelSpec) -> bool {
    if !spec.pinned() {
        return false;
    }
    let marker = model_dir(data_root, spec.id).join(INSTALLED_MARKER);
    let Ok(text) = fs::read_to_string(marker) else {
        return false;
    };
    let Ok(stored) = serde_json::from_str::<Vec<(String, String)>>(&text) else {
        return false;
    };
    stored == spec.lock()
        && spec.files.iter().all(|file| {
            // Existence and pinned size only (no hashing); catches a deleted or
            // truncated file after the marker was written.
            fs::metadata(model_dir(data_root, spec.id).join(&file.name))
                .map(|meta| meta.is_file() && meta.len() == file.size)
                .unwrap_or(false)
        })
}

pub(crate) fn status(data_root: &Path) -> Vec<ModelStatus> {
    catalogue()
        .into_iter()
        .map(|spec| {
            let state = if !spec.pinned() {
                ModelState::Unpinned
            } else if installed(data_root, &spec) {
                ModelState::Ready
            } else {
                ModelState::NotInstalled
            };
            ModelStatus {
                id: spec.id,
                display_name: spec.display_name,
                needed_for: spec.needed_for,
                licence_name: spec.licence_name,
                licence_url: spec.licence_url,
                state,
                bundled: false,
                total_bytes: spec.total_bytes(),
                file_names: spec.files.iter().map(|file| file.name.clone()).collect(),
            }
        })
        .collect()
}

/// Folder to hand to the speech worker when the model was downloaded, else `None`.
pub(crate) fn downloaded_model_dir(data_root: &Path, id: &str) -> Option<PathBuf> {
    let spec = find(id)?;
    installed(data_root, &spec).then(|| model_dir(data_root, id))
}

static DATA_ROOT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Remembers the app data folder once at start-up so the Whisper model lookup,
/// which has no `AppState`, can see downloaded models. Later calls are ignored.
pub(crate) fn register_data_root(data_root: &Path) {
    let _ = DATA_ROOT.set(data_root.to_path_buf());
}

/// Downloaded copy of the model with this catalogue id, if the registered data
/// folder holds a complete verified install of it.
pub(crate) fn registered_model_dir(id: &str) -> Option<PathBuf> {
    downloaded_model_dir(DATA_ROOT.get()?, id)
}

/// Deletes a downloaded model and any partial download of it.
pub(crate) fn remove(data_root: &Path, id: &str) -> io::Result<()> {
    for path in [model_dir(data_root, id), staging_dir(data_root, id)] {
        if path.exists() {
            fs::remove_dir_all(path)?;
        }
    }
    Ok(())
}

/// `https` on an allowed host (exact or a subdomain). `allow_loopback_http` is
/// for tests against a local server only; production passes `false`.
pub(crate) fn url_allowed(url: &str, hosts: &[&str], allow_loopback_http: bool) -> bool {
    let (scheme, rest) = match url.split_once("://") {
        Some(parts) => parts,
        None => return false,
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return false;
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if scheme.eq_ignore_ascii_case("http") {
        return allow_loopback_http && (host == "127.0.0.1" || host == "localhost");
    }
    if !scheme.eq_ignore_ascii_case("https") || authority.contains(':') {
        return false;
    }
    hosts
        .iter()
        .any(|allowed| host == *allowed || host.ends_with(&format!(".{allowed}")))
}

pub(crate) fn check_disk(needed: u64, free: Option<u64>) -> Result<(), DownloadError> {
    match free {
        Some(free) if free < needed => Err(DownloadError::InsufficientDisk { needed, free }),
        _ => Ok(()),
    }
}

/// How long the body may deliver no bytes before the download fails with a network error.
const READ_STALL_TIMEOUT: Duration = Duration::from_secs(60);

thread_local! {
    /// Per-thread so a test can shorten it without touching other tests.
    static STALL_TIMEOUT: std::cell::Cell<Duration> = const { std::cell::Cell::new(READ_STALL_TIMEOUT) };
}

/// Optional FUNG-only proxy for model downloads, e.g. `http://proxy.corp:8080`. When
/// unset, reqwest's system proxy applies (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`,
/// `NO_PROXY`, and the Windows system proxy). The value may hold credentials: it is
/// never logged or put in an error.
pub(crate) const PROXY_ENV: &str = "FUNG_DOWNLOAD_PROXY";
/// Optional PEM file of extra trusted root CAs (a TLS-inspecting corporate CA).
pub(crate) const CA_BUNDLE_ENV: &str = "FUNG_DOWNLOAD_CA_BUNDLE";

/// Network settings of the model downloader only. The LLM loopback client in
/// `graph_build.rs` does not use this: it stays no-proxy and no-redirect.
#[derive(Debug, Clone, Default)]
pub(crate) struct NetworkConfig {
    /// `Some` replaces the system proxy for this client.
    pub(crate) proxy_url: Option<String>,
    /// PEM bundle added to the trusted roots.
    pub(crate) extra_ca_pem: Option<PathBuf>,
    /// Also trust the operating system certificate store (Windows store on Windows).
    pub(crate) use_os_roots: bool,
}

impl NetworkConfig {
    /// Production settings: OS store on, plus the optional environment overrides.
    pub(crate) fn from_env() -> Self {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Self {
        let read = |name: &str| {
            lookup(name)
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        };
        NetworkConfig {
            proxy_url: read(PROXY_ENV),
            extra_ca_pem: read(CA_BUNDLE_ENV).map(PathBuf::from),
            use_os_roots: true,
        }
    }
}

/// Parses every certificate of a PEM bundle; an unreadable file, bad PEM or an empty
/// bundle is an error, so a typo never silently falls back to the default roots.
fn load_pem_bundle(path: &Path) -> Result<Vec<reqwest::Certificate>, DownloadError> {
    let bytes = fs::read(path).map_err(|_| {
        DownloadError::NetworkConfig(format!("{CA_BUNDLE_ENV}: file could not be read"))
    })?;
    let certs = reqwest::Certificate::from_pem_bundle(&bytes).map_err(|_| {
        DownloadError::NetworkConfig(format!(
            "{CA_BUNDLE_ENV}: not a valid PEM certificate bundle"
        ))
    })?;
    if certs.is_empty() {
        return Err(DownloadError::NetworkConfig(format!(
            "{CA_BUNDLE_ENV}: no certificate found"
        )));
    }
    Ok(certs)
}

/// Certificates of the OS store. Entries that fail to parse are skipped; the bundled
/// Mozilla roots stay trusted either way, so this only ever adds trust.
fn os_root_certs() -> Vec<reqwest::Certificate> {
    rustls_native_certs::load_native_certs()
        .certs
        .iter()
        .filter_map(|der| reqwest::Certificate::from_der(der.as_ref()).ok())
        .collect()
}

pub(crate) fn build_client(
    hosts: &'static [&'static str],
    allow_loopback_http: bool,
) -> Result<reqwest::blocking::Client, DownloadError> {
    build_client_with(hosts, allow_loopback_http, &NetworkConfig::from_env())
}

pub(crate) fn build_client_with(
    hosts: &'static [&'static str],
    allow_loopback_http: bool,
    network: &NetworkConfig,
) -> Result<reqwest::blocking::Client, DownloadError> {
    let mut builder = reqwest::blocking::Client::builder()
        .user_agent(concat!("FUNG/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(30))
        // No total deadline: a 1.6 GB file is slow on a weak link. A stalled body is
        // caught in `fetch_file`, which reads on a helper thread.
        .timeout(None)
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() >= 5 {
                attempt.error("too many redirects")
            } else if url_allowed(attempt.url().as_str(), hosts, allow_loopback_http) {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }));
    // Without an explicit proxy reqwest's default system proxy applies. The redirect
    // and host checks above work on URLs, so a proxy does not widen them.
    if let Some(url) = network.proxy_url.as_deref() {
        let proxy = reqwest::Proxy::all(url).map_err(|_| {
            DownloadError::NetworkConfig(format!("{PROXY_ENV}: not a valid proxy URL"))
        })?;
        builder = builder.proxy(proxy);
    }
    if network.use_os_roots {
        for cert in os_root_certs() {
            builder = builder.add_root_certificate(cert);
        }
    }
    if let Some(path) = network.extra_ca_pem.as_deref() {
        for cert in load_pem_bundle(path)? {
            builder = builder.add_root_certificate(cert);
        }
    }
    builder
        .build()
        .map_err(|error| DownloadError::Network(error.without_url().to_string()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hash_prefix(path: &Path) -> io::Result<(Sha256, u64)> {
    let mut hasher = Sha256::new();
    let mut file = fs::File::open(path)?;
    let mut buffer = vec![0u8; 256 * 1024];
    let mut length = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok((hasher, length));
        }
        hasher.update(&buffer[..read]);
        length += read as u64;
    }
}

/// Downloads one file into `staging`, resuming a partial one, and verifies it.
fn fetch_file(
    client: &reqwest::blocking::Client,
    file: &FileSpec,
    staging: &Path,
    hosts: &[&str],
    allow_loopback_http: bool,
    cancel: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), DownloadError> {
    if !url_allowed(&file.url, hosts, allow_loopback_http) {
        return Err(DownloadError::HostNotAllowed(file.name.clone()));
    }
    let target = staging.join(&file.name);
    let partial = staging.join(format!("{}.partial", file.name));

    // A finished file from an interrupted earlier attempt is reused if it verifies.
    if target.is_file() {
        let (hasher, length) = hash_prefix(&target)?;
        if length == file.size && hex(&hasher.finalize()) == file.sha256 {
            on_bytes(file.size);
            return Ok(());
        }
        fs::remove_file(&target)?;
    }

    let (mut hasher, mut received) = if partial.is_file() {
        let (hasher, length) = hash_prefix(&partial)?;
        if length > file.size {
            fs::remove_file(&partial)?;
            (Sha256::new(), 0)
        } else {
            (hasher, length)
        }
    } else {
        (Sha256::new(), 0)
    };

    if received < file.size {
        let mut request = client.get(&file.url);
        if received > 0 {
            request = request.header(reqwest::header::RANGE, format!("bytes={received}-"));
        }
        // The wait for response headers is guarded the same way as the body.
        let stall = STALL_TIMEOUT.with(|cell| cell.get());
        let (head_sender, head) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let _ = head_sender.send(request.send().map_err(|error| error.to_string()));
        });
        let waiting_since = std::time::Instant::now();
        let mut response = loop {
            if cancel.load(Ordering::Relaxed) {
                // Keep (or start) the partial file so the next attempt can resume.
                fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&partial)?;
                return Err(DownloadError::Cancelled);
            }
            match head.recv_timeout(Duration::from_millis(250)) {
                Ok(result) => break result.map_err(DownloadError::Network)?,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if waiting_since.elapsed() >= stall {
                        return Err(DownloadError::Network("download stalled".to_string()));
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(DownloadError::Network("connection closed".to_string()));
                }
            }
        };
        if !url_allowed(response.url().as_str(), hosts, allow_loopback_http) {
            return Err(DownloadError::HostNotAllowed(file.name.clone()));
        }
        let status = response.status();
        let append = if status == reqwest::StatusCode::PARTIAL_CONTENT {
            true
        } else if status.is_success() {
            // The server ignored the range: start this file again from zero.
            hasher = Sha256::new();
            received = 0;
            false
        } else {
            return Err(DownloadError::Network(format!("HTTP {status}")));
        };

        let mut out = if append {
            fs::OpenOptions::new().append(true).open(&partial)?
        } else {
            fs::File::create(&partial)?
        };
        // Read on a helper thread so a silent connection cannot block Cancel: this
        // loop waits for chunks with a short tick and checks the cancel flag and
        // the stall deadline on every tick. A reader stuck in the socket is left
        // to die with the connection once we drop the channel.
        let (sender, chunks) = std::sync::mpsc::sync_channel::<Result<Vec<u8>, String>>(4);
        std::thread::spawn(move || {
            let mut buffer = vec![0u8; 256 * 1024];
            loop {
                match response.read(&mut buffer) {
                    Ok(0) => {
                        let _ = sender.send(Ok(Vec::new()));
                        return;
                    }
                    Ok(read) => {
                        if sender.send(Ok(buffer[..read].to_vec())).is_err() {
                            return;
                        }
                    }
                    Err(error) => {
                        let _ = sender.send(Err(error.to_string()));
                        return;
                    }
                }
            }
        });
        let mut last_progress = std::time::Instant::now();
        loop {
            if cancel.load(Ordering::Relaxed) {
                // Keep the partial file so the next attempt can resume.
                out.sync_all()?;
                return Err(DownloadError::Cancelled);
            }
            let chunk = match chunks.recv_timeout(Duration::from_millis(250)) {
                Ok(chunk) => chunk,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if last_progress.elapsed() >= stall {
                        out.sync_all()?;
                        return Err(DownloadError::Network("download stalled".to_string()));
                    }
                    continue;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(DownloadError::Network("connection closed".to_string()));
                }
            };
            last_progress = std::time::Instant::now();
            let data = chunk.map_err(DownloadError::Network)?;
            let read = data.len();
            if read == 0 {
                break;
            }
            received += read as u64;
            if received > file.size {
                drop(out);
                let _ = fs::remove_file(&partial);
                return Err(DownloadError::Integrity(file.name.clone()));
            }
            hasher.update(&data);
            out.write_all(&data)?;
            on_bytes(received);
        }
        out.sync_all()?;
    }

    if received != file.size || hex(&hasher.finalize()) != file.sha256 {
        let _ = fs::remove_file(&partial);
        return Err(DownloadError::Integrity(file.name.clone()));
    }
    fs::rename(&partial, &target)?;
    Ok(())
}

/// Downloads and installs one model. Idempotent: a ready model returns at once,
/// and verified or partial files from an interrupted attempt are reused.
#[allow(clippy::too_many_arguments)]
pub(crate) fn install(
    data_root: &Path,
    spec: &ModelSpec,
    client: &reqwest::blocking::Client,
    hosts: &[&str],
    allow_loopback_http: bool,
    free_bytes: Option<u64>,
    cancel: &AtomicBool,
    on_progress: &dyn Fn(DownloadProgress),
) -> Result<(), DownloadError> {
    if !spec.pinned() {
        return Err(DownloadError::NotPinned);
    }
    if installed(data_root, spec) {
        return Ok(());
    }
    check_disk(
        spec.total_bytes().saturating_add(DISK_MARGIN_BYTES),
        free_bytes,
    )?;

    let staging = staging_dir(data_root, spec.id);
    fs::create_dir_all(&staging)?;

    let total_bytes = spec.total_bytes();
    let mut base = 0u64;
    for (index, file) in spec.files.iter().enumerate() {
        fetch_file(
            client,
            file,
            &staging,
            hosts,
            allow_loopback_http,
            cancel,
            &mut |bytes| {
                on_progress(DownloadProgress {
                    done_bytes: base + bytes,
                    total_bytes,
                    done_files: index,
                    total_files: spec.files.len(),
                });
            },
        )?;
        base += file.size;
        on_progress(DownloadProgress {
            done_bytes: base,
            total_bytes,
            done_files: index + 1,
            total_files: spec.files.len(),
        });
    }

    fs::write(
        staging.join(INSTALLED_MARKER),
        serde_json::to_vec(&spec.lock()).map_err(io::Error::other)?,
    )?;
    let destination = model_dir(data_root, spec.id);
    if destination.exists() {
        fs::remove_dir_all(&destination)?;
    }
    fs::rename(&staging, &destination)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("fung-asr-dl-{tag}-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sha(bytes: &[u8]) -> String {
        hex(&Sha256::digest(bytes))
    }

    /// Real network download of OpenThai Edge from Hugging Face. Ignored by
    /// default; run by hand with `FUNG_REAL_DOWNLOAD_DIR` set to an empty folder:
    /// `cargo test --lib real_download_openthai -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn real_download_openthai_edge_from_huggingface() {
        let root = PathBuf::from(
            std::env::var("FUNG_REAL_DOWNLOAD_DIR").expect("set FUNG_REAL_DOWNLOAD_DIR"),
        );
        fs::create_dir_all(&root).unwrap();
        let spec = find("openthai-edge").unwrap();
        let client = build_client(ALLOWED_HOSTS, false).unwrap();
        let last = std::sync::atomic::AtomicU64::new(0);
        let result = install(
            &root,
            &spec,
            &client,
            ALLOWED_HOSTS,
            false,
            None,
            &AtomicBool::new(false),
            &|p| {
                let mb = p.done_bytes / 1_048_576;
                if mb >= last.load(Ordering::Relaxed) + 20 {
                    last.store(mb, Ordering::Relaxed);
                    println!(
                        "progress {} / {} MB, files {}/{}",
                        mb,
                        p.total_bytes / 1_048_576,
                        p.done_files,
                        p.total_files
                    );
                }
            },
        );
        println!(
            "install result: {:?}",
            result.as_ref().map_err(|e| e.code())
        );
        result.unwrap();
        assert!(installed(&root, &spec));
        assert!(downloaded_model_dir(&root, "openthai-edge").is_some());
    }

    struct TestServer {
        url: String,
        ranges: Arc<Mutex<Vec<Option<String>>>>,
    }

    /// Serves `body` on `/file`; honours `Range: bytes=N-` unless `ignore_range`.
    fn serve(body: Vec<u8>, ignore_range: bool) -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&ranges);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut range = None;
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 {
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(value) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        range = Some(value.trim().trim_end_matches('-').to_string());
                    }
                    line.clear();
                }
                seen.lock().unwrap().push(range.clone());
                let start = if ignore_range {
                    0
                } else {
                    range
                        .as_deref()
                        .and_then(|v| v.parse::<usize>().ok())
                        .unwrap_or(0)
                };
                let head = if start > 0 {
                    format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",
                        body.len() - start, start, body.len() - 1, body.len()
                    )
                } else {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                };
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&body[start..]);
            }
        });
        TestServer {
            url: format!("http://127.0.0.1:{port}/file"),
            ranges,
        }
    }

    fn spec_for(server: &TestServer, body: &[u8]) -> ModelSpec {
        ModelSpec {
            id: "test-model",
            display_name: "Test",
            needed_for: "test",
            licence_name: "test",
            licence_url: "",
            files: vec![FileSpec {
                name: "model.bin".to_string(),
                url: server.url.clone(),
                size: body.len() as u64,
                sha256: sha(body),
            }],
        }
    }

    #[test]
    fn a_stalled_download_fails_instead_of_hanging() {
        // Sends the headers and half the body, then goes silent.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 && !line.trim().is_empty() {
                    line.clear();
                }
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK
Content-Length: 100

01234",
                );
                std::thread::sleep(std::time::Duration::from_secs(30));
            }
        });
        let body = vec![b'x'; 100];
        let server = TestServer {
            url: format!("http://127.0.0.1:{port}/file"),
            ranges: Arc::new(Mutex::new(Vec::new())),
        };
        let spec = spec_for(&server, &body);
        let dir = tempfile::tempdir().unwrap();
        STALL_TIMEOUT.with(|cell| cell.set(Duration::from_millis(600)));
        let client = client();
        let started = std::time::Instant::now();
        let result = install(
            dir.path(),
            &spec,
            &client,
            &[],
            true,
            None,
            &AtomicBool::new(false),
            &|_| {},
        );
        assert!(
            matches!(result, Err(DownloadError::Network(_))),
            "{result:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    fn client() -> reqwest::blocking::Client {
        build_client_with(&[], true, &NetworkConfig::default()).unwrap()
    }

    fn run(root: &Path, spec: &ModelSpec, cancel: &AtomicBool) -> Result<(), DownloadError> {
        install(root, spec, &client(), &[], true, None, cancel, &|_| {})
    }

    #[test]
    fn only_models_with_pinned_files_can_be_downloaded() {
        let turbo = find("large-v3-turbo").unwrap();
        assert!(turbo.pinned());
        assert_eq!(turbo.files.len(), 5);
        for file in &turbo.files {
            assert_eq!(file.sha256.len(), 64, "{}", file.name);
            assert!(
                file.sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                "{}",
                file.name
            );
            assert!(file.size > 0, "{}", file.name);
            assert!(
                !file.name.contains(['/', '\\']) && file.name != "..",
                "{}",
                file.name
            );
            assert!(url_allowed(&file.url, ALLOWED_HOSTS, false), "{}", file.url);
            assert!(
                file.url
                    .contains("/resolve/0a363e9161cbc7ed1431c9597a8ceaf0c4f78fcf/"),
                "pinned to one commit"
            );
        }
        assert_eq!(
            turbo.total_bytes(),
            2263 + 1_617_884_929 + 340 + 2_710_337 + 1_068_114
        );
        // A CDN host the repository redirects to must be accepted for redirects.
        assert!(url_allowed(
            "https://us.aws.cdn.hf.co/xet-bridge-us/x",
            ALLOWED_HOSTS,
            false
        ));

        let thai = find("openthai-edge").unwrap();
        assert!(thai.pinned());
        assert_eq!(thai.files.len(), 7);
        for file in &thai.files {
            assert_eq!(file.sha256.len(), 64, "{}", file.name);
            assert!(
                file.sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                "{}",
                file.name
            );
            assert!(
                !file.name.contains(['/', '\\']) && file.name != "..",
                "{}",
                file.name
            );
            assert!(url_allowed(&file.url, ALLOWED_HOSTS, false), "{}", file.url);
            assert!(
                file.url
                    .contains("/resolve/c4124d6ff6e0df7b82b0199b3098726691b710f6/"),
                "pinned to one commit"
            );
        }
        assert_eq!(
            thai.total_bytes(),
            115_283_854 + 25_941_828 + 84_342 + 41_929 + 441 + 8_308 + 1_430
        );
        assert!(
            thai.files.iter().any(|f| f.name == "LICENSE")
                && thai.files.iter().any(|f| f.name == "NOTICE")
        );

        // A model with no files is refused and touches nothing.
        let unpinned = ModelSpec {
            files: Vec::new(),
            ..thai
        };
        let root = temp_dir("unpinned");
        let result = run(&root, &unpinned, &AtomicBool::new(false));
        assert!(matches!(result, Err(DownloadError::NotPinned)));
        let rows = status(&root);
        assert_eq!(
            rows.iter()
                .find(|r| r.id == "large-v3-turbo")
                .unwrap()
                .state,
            ModelState::NotInstalled
        );
        assert!(
            !models_root(&root).exists(),
            "a refused request touches nothing"
        );
    }

    #[test]
    fn a_matching_file_is_installed_and_reported_ready() {
        let body = vec![7u8; 600_000];
        let server = serve(body.clone(), false);
        let root = temp_dir("ok");
        let spec = spec_for(&server, &body);
        run(&root, &spec, &AtomicBool::new(false)).unwrap();
        assert!(installed(&root, &spec));
        assert_eq!(
            fs::read(model_dir(&root, "test-model").join("model.bin")).unwrap(),
            body
        );
        assert!(!staging_dir(&root, "test-model").exists());
        // Idempotent: a second call does not contact the server again.
        let calls = server.ranges.lock().unwrap().len();
        run(&root, &spec, &AtomicBool::new(false)).unwrap();
        assert_eq!(server.ranges.lock().unwrap().len(), calls);
    }

    #[test]
    fn a_hash_mismatch_deletes_the_file_and_installs_nothing() {
        let body = vec![1u8; 4096];
        let server = serve(body.clone(), false);
        let root = temp_dir("bad-hash");
        let mut spec = spec_for(&server, &body);
        spec.files[0].sha256 = sha(b"something else");
        let result = run(&root, &spec, &AtomicBool::new(false));
        assert!(matches!(result, Err(DownloadError::Integrity(_))));
        assert!(!model_dir(&root, "test-model").exists());
        assert!(!staging_dir(&root, "test-model")
            .join("model.bin.partial")
            .exists());
        assert!(!installed(&root, &spec));
    }

    #[test]
    fn a_partial_file_resumes_with_a_range_request() {
        let body: Vec<u8> = (0..200_000u32).map(|n| (n % 251) as u8).collect();
        let server = serve(body.clone(), false);
        let root = temp_dir("resume");
        let spec = spec_for(&server, &body);
        let staging = staging_dir(&root, "test-model");
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("model.bin.partial"), &body[..70_000]).unwrap();
        run(&root, &spec, &AtomicBool::new(false)).unwrap();
        assert_eq!(server.ranges.lock().unwrap()[0].as_deref(), Some("70000"));
        assert!(installed(&root, &spec));
    }

    #[test]
    fn a_server_that_ignores_the_range_restarts_the_file() {
        let body: Vec<u8> = (0..150_000u32).map(|n| (n % 241) as u8).collect();
        let server = serve(body.clone(), true);
        let root = temp_dir("no-range");
        let spec = spec_for(&server, &body);
        let staging = staging_dir(&root, "test-model");
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("model.bin.partial"), &body[..50_000]).unwrap();
        run(&root, &spec, &AtomicBool::new(false)).unwrap();
        assert!(installed(&root, &spec));
    }

    #[test]
    fn cancelling_keeps_the_partial_file_and_installs_nothing() {
        let body = vec![9u8; 2_000_000];
        let server = serve(body.clone(), false);
        let root = temp_dir("cancel");
        let spec = spec_for(&server, &body);
        let result = run(&root, &spec, &AtomicBool::new(true));
        assert!(matches!(result, Err(DownloadError::Cancelled)));
        assert!(!model_dir(&root, "test-model").exists());
        assert!(staging_dir(&root, "test-model")
            .join("model.bin.partial")
            .exists());
    }

    #[test]
    fn only_https_on_allowed_hosts_is_accepted_and_nothing_is_contacted_otherwise() {
        let hosts = ["huggingface.co"];
        assert!(url_allowed("https://huggingface.co/a/b", &hosts, false));
        assert!(url_allowed("https://cdn.huggingface.co/a", &hosts, false));
        for bad in [
            "http://huggingface.co/a",
            "https://huggingface.co.evil.example/a",
            "https://evil.example/huggingface.co",
            "https://user@huggingface.co/a",
            "https://huggingface.co:8443/a",
            "ftp://huggingface.co/a",
            "huggingface.co/a",
            "http://127.0.0.1:1/a",
        ] {
            assert!(!url_allowed(bad, &hosts, false), "{bad}");
        }
        assert!(
            url_allowed("http://127.0.0.1:1/a", &hosts, true),
            "loopback http only when a test asks for it"
        );

        let root = temp_dir("host");
        let spec = ModelSpec {
            files: vec![FileSpec {
                name: "m.bin".into(),
                url: "https://evil.example/m.bin".into(),
                size: 1,
                sha256: sha(b"x"),
            }],
            ..find("openthai-edge").unwrap()
        };
        let result = install(
            &root,
            &spec,
            &client(),
            &hosts,
            false,
            None,
            &AtomicBool::new(false),
            &|_| {},
        );
        assert!(matches!(result, Err(DownloadError::HostNotAllowed(_))));
    }

    #[test]
    fn too_little_disk_space_refuses_before_any_request() {
        assert!(matches!(
            check_disk(10_000, Some(9_999)),
            Err(DownloadError::InsufficientDisk {
                needed: 10_000,
                free: 9_999
            })
        ));
        assert!(check_disk(10_000, Some(10_000)).is_ok());
        assert!(
            check_disk(10_000, None).is_ok(),
            "an unknown answer is not a refusal"
        );

        let body = vec![1u8; 100];
        let server = serve(body.clone(), false);
        let root = temp_dir("disk");
        let spec = spec_for(&server, &body);
        let result = install(
            &root,
            &spec,
            &client(),
            &[],
            true,
            Some(10),
            &AtomicBool::new(false),
            &|_| {},
        );
        assert!(matches!(
            result,
            Err(DownloadError::InsufficientDisk { .. })
        ));
        assert!(server.ranges.lock().unwrap().is_empty());
    }

    #[test]
    fn installed_is_false_when_a_file_is_deleted_or_truncated() {
        let body = vec![5u8; 50_000];
        let server = serve(body.clone(), false);
        let root = temp_dir("reverify");
        let spec = spec_for(&server, &body);
        run(&root, &spec, &AtomicBool::new(false)).unwrap();
        assert!(installed(&root, &spec));
        let file = model_dir(&root, "test-model").join("model.bin");

        // Truncated: marker still matches but the size no longer does.
        fs::write(&file, &body[..body.len() - 1]).unwrap();
        assert!(!installed(&root, &spec), "truncated file");
        assert!(downloaded_model_dir(&root, "test-model").is_none());

        // Same size again is trusted (cheap check, no hashing).
        fs::write(&file, &body).unwrap();
        assert!(installed(&root, &spec));

        // Deleted.
        fs::remove_file(&file).unwrap();
        assert!(!installed(&root, &spec), "deleted file");
    }

    /// Answers `/start` with a 302 to the given `Location`, and any other path with 200 "ok".
    fn redirect_server(location: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                let _ = reader.read_line(&mut first);
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 && !line.trim().is_empty() {
                    line.clear();
                }
                let reply = if first.starts_with("GET /start") {
                    format!(
                        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                } else {
                    "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok"
                        .to_string()
                };
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    /// Runs a GET on a helper thread so a hang fails the test instead of blocking it.
    fn get_with_deadline(url: String) -> (u16, String) {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let response = client().get(&url).send().unwrap();
            let status = response.status().as_u16();
            let final_url = response.url().to_string();
            let _ = tx.send((status, final_url));
        });
        rx.recv_timeout(Duration::from_secs(20))
            .expect("request did not finish in time")
    }

    /// Replies to every request with the given status line and no body.
    fn status_server(status_line: &'static str) -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 0 && !line.trim().is_empty() {
                    line.clear();
                }
                let reply = format!(
                    "HTTP/1.1 {status_line}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(reply.as_bytes());
            }
        });
        TestServer {
            url: format!("http://127.0.0.1:{port}/file"),
            ranges: Arc::new(Mutex::new(Vec::new())),
        }
    }

    #[test]
    fn an_error_status_fails_the_download_and_installs_nothing() {
        let body = b"0123456789".to_vec();
        for status_line in [
            "404 Not Found",
            "416 Range Not Satisfiable",
            "500 Internal Server Error",
            "503 Service Unavailable",
        ] {
            let server = status_server(status_line);
            let root = temp_dir("error-status");
            let spec = spec_for(&server, &body);
            let result = run(&root, &spec, &AtomicBool::new(false));
            match result {
                Err(DownloadError::Network(message)) => {
                    assert!(
                        message.contains(&status_line[..3]),
                        "{status_line}: {message}"
                    );
                }
                other => panic!("{status_line}: expected a network error, got {other:?}"),
            }
            assert!(!installed(&root, &spec), "{status_line}");
            assert!(
                downloaded_model_dir(&root, "test-model").is_none(),
                "{status_line}"
            );
        }
    }

    #[test]
    fn a_redirect_within_allowed_hosts_is_followed() {
        // A relative Location resolves to the same loopback host, which is allowed.
        let base = redirect_server("/final".to_string());
        let (status, final_url) = get_with_deadline(format!("{base}/start"));
        assert_eq!(status, 200);
        assert_eq!(final_url, format!("{base}/final"));
    }

    #[test]
    fn a_redirect_to_a_non_allowed_host_is_refused() {
        for location in ["http://evil.example/x", "https://evil.example/x"] {
            let base = redirect_server(location.to_string());
            let (status, final_url) = get_with_deadline(format!("{base}/start"));
            assert_eq!(status, 302, "{location}: redirect must not be followed");
            assert!(final_url.starts_with(&base), "{final_url}");
        }
    }

    #[test]
    fn removing_deletes_the_model_and_its_partial_download() {
        let root = temp_dir("remove");
        fs::create_dir_all(model_dir(&root, "x")).unwrap();
        fs::create_dir_all(staging_dir(&root, "x")).unwrap();
        remove(&root, "x").unwrap();
        assert!(!model_dir(&root, "x").exists());
        assert!(!staging_dir(&root, "x").exists());
        remove(&root, "x").unwrap();
    }

    // ---- proxy and custom CA ----

    fn proxy_base(server: &TestServer) -> String {
        server.url.strip_suffix("/file").unwrap().to_string()
    }

    #[test]
    fn network_config_reads_only_the_two_fung_settings() {
        let config = NetworkConfig::from_lookup(|name| match name {
            PROXY_ENV => Some("  http://proxy.example:3128 ".to_string()),
            CA_BUNDLE_ENV => Some("C:/certs/corp.pem".to_string()),
            _ => None,
        });
        assert_eq!(
            config.proxy_url.as_deref(),
            Some("http://proxy.example:3128")
        );
        assert_eq!(
            config.extra_ca_pem,
            Some(PathBuf::from("C:/certs/corp.pem"))
        );
        assert!(config.use_os_roots);

        let blank = NetworkConfig::from_lookup(|_| Some("   ".to_string()));
        assert!(blank.proxy_url.is_none() && blank.extra_ca_pem.is_none());
    }

    #[test]
    fn a_download_goes_through_the_configured_proxy() {
        let body = b"model bytes through a proxy".to_vec();
        // The proxy answers every request. The real target is a dead port, so the
        // download can only succeed if the request was sent to the proxy.
        let proxy = serve(body.clone(), false);
        let target = TestServer {
            url: "http://127.0.0.1:1/file".to_string(),
            ranges: Arc::new(Mutex::new(Vec::new())),
        };
        let spec = spec_for(&target, &body);
        let dir = tempfile::tempdir().unwrap();
        let config = NetworkConfig {
            proxy_url: Some(proxy_base(&proxy)),
            ..NetworkConfig::default()
        };
        let proxied = build_client_with(&[], true, &config).unwrap();
        install(
            dir.path(),
            &spec,
            &proxied,
            &[],
            true,
            None,
            &AtomicBool::new(false),
            &|_| {},
        )
        .unwrap();
        assert!(installed(dir.path(), &spec));

        // Without the proxy the same download fails.
        let direct = tempfile::tempdir().unwrap();
        let result = install(
            direct.path(),
            &spec,
            &client(),
            &[],
            true,
            None,
            &AtomicBool::new(false),
            &|_| {},
        );
        assert!(
            matches!(result, Err(DownloadError::Network(_))),
            "{result:?}"
        );
    }

    #[test]
    fn a_proxy_does_not_bypass_hash_pinning() {
        let proxy = serve(b"tampered by the proxy".to_vec(), false);
        let target = TestServer {
            url: "http://127.0.0.1:1/file".to_string(),
            ranges: Arc::new(Mutex::new(Vec::new())),
        };
        let spec = spec_for(&target, b"the pinned content");
        let dir = tempfile::tempdir().unwrap();
        let config = NetworkConfig {
            proxy_url: Some(proxy_base(&proxy)),
            ..NetworkConfig::default()
        };
        let client = build_client_with(&[], true, &config).unwrap();
        let result = install(
            dir.path(),
            &spec,
            &client,
            &[],
            true,
            None,
            &AtomicBool::new(false),
            &|_| {},
        );
        assert!(
            matches!(result, Err(DownloadError::Integrity(_))),
            "{result:?}"
        );
        assert!(!installed(dir.path(), &spec));
    }

    #[test]
    fn a_bad_proxy_setting_fails_closed_without_echoing_credentials() {
        let config = NetworkConfig {
            proxy_url: Some("http://user:s3cret-pass@[bad".to_string()),
            ..NetworkConfig::default()
        };
        let error = build_client_with(&[], true, &config).unwrap_err();
        assert_eq!(error.code(), "network_config");
        let shown = format!("{error:?} {}", error.detail());
        assert!(
            !shown.contains("s3cret-pass") && !shown.contains("user:"),
            "{shown}"
        );
    }

    struct TestPki {
        ca_pem: String,
        leaf_cert: rustls::pki_types::CertificateDer<'static>,
        leaf_key: rustls::pki_types::PrivateKeyDer<'static>,
    }

    /// A throw-away CA and a `localhost` certificate signed by it, made per test run.
    fn test_pki() -> TestPki {
        let ca_key = rcgen::KeyPair::generate().unwrap();
        let mut ca_params = rcgen::CertificateParams::new(Vec::new()).unwrap();
        ca_params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        ca_params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "FUNG test CA");
        let ca = ca_params.self_signed(&ca_key).unwrap();
        let leaf_key = rcgen::KeyPair::generate().unwrap();
        let leaf_params = rcgen::CertificateParams::new(vec!["localhost".to_string()]).unwrap();
        let leaf = leaf_params.signed_by(&leaf_key, &ca, &ca_key).unwrap();
        TestPki {
            ca_pem: ca.pem(),
            leaf_cert: leaf.der().clone(),
            leaf_key: rustls::pki_types::PrivatePkcs8KeyDer::from(leaf_key.serialize_der()).into(),
        }
    }

    /// Serves `body` over TLS on `localhost` for up to `connections` connections.
    fn tls_server(pki: TestPki, body: Vec<u8>, connections: usize) -> u16 {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![pki.leaf_cert], pki.leaf_key)
            .unwrap();
        let config = Arc::new(config);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for stream in listener.incoming().take(connections) {
                let Ok(mut tcp) = stream else { break };
                let Ok(mut conn) = rustls::ServerConnection::new(Arc::clone(&config)) else {
                    continue;
                };
                let mut tls = rustls::Stream::new(&mut conn, &mut tcp);
                let mut buf = [0u8; 2048];
                // A failed handshake (untrusted client) ends this connection only.
                if tls.read(&mut buf).is_err() {
                    continue;
                }
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = tls.write_all(head.as_bytes());
                let _ = tls.write_all(&body);
                let _ = tls.flush();
                conn.send_close_notify();
                let _ = conn.complete_io(&mut tcp);
            }
        });
        port
    }

    fn write_pem(dir: &Path, name: &str, pem: &str) -> PathBuf {
        let path = dir.join(name);
        fs::write(&path, pem).unwrap();
        path
    }

    #[test]
    fn an_extra_ca_makes_a_private_ca_server_trusted_and_nothing_else_does() {
        let pki = test_pki();
        let dir = tempfile::tempdir().unwrap();
        let ca_path = write_pem(dir.path(), "corp.pem", &pki.ca_pem);
        let port = tls_server(pki, b"hello over tls".to_vec(), 2);
        let url = format!("https://localhost:{port}/");

        // Default trust (bundled roots only): the private CA is rejected.
        let plain = build_client_with(&[], true, &NetworkConfig::default()).unwrap();
        assert!(
            plain.get(&url).send().is_err(),
            "private CA must not be trusted by default"
        );

        let trusting = NetworkConfig {
            extra_ca_pem: Some(ca_path),
            ..NetworkConfig::default()
        };
        let client = build_client_with(&[], true, &trusting).unwrap();
        let response = client.get(&url).send().unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.text().unwrap(), "hello over tls");
    }

    #[test]
    fn a_bad_ca_bundle_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let pki = test_pki();
        let two = format!("{}{}", pki.ca_pem, test_pki().ca_pem);
        let two_path = write_pem(dir.path(), "two.pem", &two);
        assert_eq!(load_pem_bundle(&two_path).unwrap().len(), 2);

        let garbage = write_pem(dir.path(), "garbage.pem", "this is not a certificate");
        let empty = write_pem(dir.path(), "empty.pem", "");
        let broken = write_pem(
            dir.path(),
            "broken.pem",
            "-----BEGIN CERTIFICATE-----\n!!!not base64!!!\n-----END CERTIFICATE-----\n",
        );
        for path in [garbage, empty, broken, dir.path().join("missing.pem")] {
            let config = NetworkConfig {
                extra_ca_pem: Some(path.clone()),
                ..NetworkConfig::default()
            };
            let error = build_client_with(&[], true, &config).unwrap_err();
            assert_eq!(error.code(), "network_config", "{}", path.display());
            let shown = format!("{error:?} {}", error.detail());
            assert!(!shown.contains(dir.path().to_str().unwrap()), "{shown}");
        }
    }

    #[test]
    fn the_os_certificate_store_loads_without_breaking_the_client() {
        // Content depends on the machine; the client must build either way.
        let config = NetworkConfig {
            use_os_roots: true,
            ..NetworkConfig::default()
        };
        build_client_with(&[], true, &config).unwrap();
    }
}
