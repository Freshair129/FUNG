//! Loopback HTTP API the desktop exposes to same-machine clients — today the
//! FUNG web dashboard opened in a browser on this PC. It is what lets the web
//! surface list and play recordings **without any audio leaving the machine**:
//! the browser reads straight from the desktop's own GenesisBlockDB ledger and
//! chunk files over `127.0.0.1`.
//!
//! Hand-rolled HTTP/1.1 over `TcpListener`, like the mobile gateway
//! (`mobile::handle_gateway_stream`), rather than a server crate: the whole
//! surface is a handful of GET routes, one upload, and a CORS preflight.
//!
//! The upload (`POST /recordings/import`) is how a recording made *in the
//! browser* — which has no Whisper and no GenesisBlockDB — gets transcribed:
//! the page sends the bytes to the desktop on the same machine, the desktop
//! takes custody of the file and runs the normal import pipeline, and the
//! page polls `/jobs/{id}` then reads `/recordings/{id}/transcript`. Still
//! nothing leaves the PC.
//!
//! Boundary (see `docs/appendices/E-egress-register.md` §2):
//! - Binds loopback by default. A second, opt-in listener on `0.0.0.0`
//!   (`set_lan`) serves the same routes plus the embedded phone page at `/`
//!   so a browser on the same Wi-Fi can play recordings without the cloud
//!   web or a certificate; it is stoppable and gone when the app exits.
//! - Every route except `/`, `/index.html` and `/health` needs the per-launch
//!   bearer token. The desktop hands it to the user as a *connect URL*
//!   (`http://127.0.0.1:PORT/#TOKEN`, or the LAN address in a QR) to paste
//!   or scan once; the browser then sends it as `Authorization: Bearer` for
//!   JSON and as `?token=` for `<audio src>`, which cannot carry headers.
//! - CORS reflects only allow-listed origins (the production web origin and
//!   local dev servers), so a random page open in the same browser cannot
//!   read the response even if it somehow learned the token.

use crate::{
    audio_custody, genesis_adapter, recording_output::RecordingOutputManager, AppState,
    WhisperRuntime,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use uuid::Uuid;

/// Browser origins allowed to read this API cross-origin. Local dev servers
/// (`http://localhost:*`, `http://127.0.0.1:*`) are allowed by rule in
/// [`origin_allowed`]; anything else must be listed here or in the
/// `FUNG_WEB_ORIGINS` environment variable (comma-separated).
const WEB_ORIGINS: &[&str] = &["https://fung-seven.vercel.app"];

/// A request head larger than this is not a browser asking for a recording.
const MAX_REQUEST_HEAD: usize = 16 * 1024;
const REQUEST_READ_TIMEOUT: Duration = Duration::from_secs(5);

/// Largest upload accepted on `POST /recordings/import`. WebM/Opus at the
/// dashboard's 128 kbit/s is ~58 MB per hour; this leaves room for a long
/// meeting or a WAV without letting a page exhaust memory.
const MAX_UPLOAD_BYTES: usize = 512 * 1024 * 1024;

/// What the upload route needs beyond the ledger: where to keep the file
/// and the worker that transcribes it. `None` on a listener that has no
/// runtime (tests), in which case the route answers `503`.
pub(crate) struct ImportHost {
    pub(crate) genesis: Arc<genesis_block_native::Storage>,
    pub(crate) recording_output: Arc<Mutex<RecordingOutputManager>>,
    pub(crate) runtime: WhisperRuntime,
}

/// Stitching an hour of audio into one WAV takes real time and memory, and
/// each request runs on its own thread. Cap in-flight connections so a
/// misbehaving page cannot pile them up; a rejected request simply retries.
const MAX_IN_FLIGHT: usize = 8;

/// The page a phone's browser gets at `/` when LAN sharing is on: a
/// self-contained recordings list + player that talks to this same origin,
/// so there is no cross-origin, no mixed content, and nothing fetched from
/// the internet. Served token-less; every API call it makes carries the
/// token the user scanned.
const PHONE_PAGE: &str = include_str!("../assets/local_recordings.html");

/// The opt-in LAN half of the listener. Separate from the loopback one so it
/// can be turned off without disturbing a same-machine web session, and so
/// its exposure is a deliberate act rather than a side effect of starting
/// the API.
#[derive(Debug, Clone)]
pub(crate) struct LanShare {
    pub(crate) bind: String,
    stop: Arc<AtomicBool>,
}

/// Server-side state for a running listener. `token` is generated per launch
/// and never persisted: restarting the desktop invalidates every pasted or
/// scanned connect URL, which is the intended lifetime.
#[derive(Debug, Clone)]
pub(crate) struct LocalApiControl {
    pub(crate) bind: String,
    pub(crate) token: String,
    pub(crate) lan: Option<LanShare>,
}

impl LocalApiControl {
    /// The one string a user pastes into the web dashboard. The token rides in
    /// the fragment so it never appears in a request line or a server log.
    pub(crate) fn connect_url(&self) -> String {
        format!("http://{}/#{}", self.bind, self.token)
    }

    /// What the phone scans: this machine's LAN address plus the LAN
    /// listener's port. `None` until LAN sharing is on or when no non-loopback
    /// IPv4 can be determined (the UI then says so instead of guessing).
    pub(crate) fn lan_url(&self) -> Option<String> {
        let lan = self.lan.as_ref()?;
        let (_, port) = lan.bind.rsplit_once(':')?;
        let ip = crate::primary_lan_ipv4()?;
        Some(format!("http://{ip}:{port}/#{}", self.token))
    }
}

/// What the `start_local_api` / `set_local_api_lan` commands return to the
/// desktop UI.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LocalApiInfo {
    pub(crate) bind: String,
    pub(crate) token: String,
    pub(crate) connect_url: String,
    pub(crate) lan_enabled: bool,
    pub(crate) lan_bind: Option<String>,
    pub(crate) lan_url: Option<String>,
}

fn info(control: &LocalApiControl) -> LocalApiInfo {
    LocalApiInfo {
        bind: control.bind.clone(),
        token: control.token.clone(),
        connect_url: control.connect_url(),
        lan_enabled: control.lan.is_some(),
        lan_bind: control.lan.as_ref().map(|lan| lan.bind.clone()),
        lan_url: control.lan_url(),
    }
}

/// RAII decrement for the in-flight counter, held for the lifetime of a
/// connection thread so the slot is freed on every exit path including a
/// panic unwinding out of the handler (same shape as `fungwire_server`).
struct SlotGuard(Arc<AtomicUsize>);

impl Drop for SlotGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Starts the listener if it is not already running and returns its
/// connection details. Idempotent: a second call returns the same bind and
/// token rather than rotating them, so the desktop UI can re-read the connect
/// URL without invalidating a web session that already pasted it.
pub(crate) fn start(state: &AppState) -> std::io::Result<LocalApiInfo> {
    let mut current = state.local_api.lock().expect("local api mutex poisoned");
    if let Some(control) = current.as_ref() {
        return Ok(info(control));
    }

    let listener = TcpListener::bind("127.0.0.1:0")?;
    let bind = listener.local_addr()?.to_string();
    // Two v4 UUIDs give 256 bits of randomness as 64 hex characters.
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let control = LocalApiControl {
        bind,
        token,
        lan: None,
    };

    // The loopback listener lives as long as the app; its stop flag is
    // never set, it exists so both listeners share one accept loop.
    spawn_listener(
        listener,
        state.genesis.clone(),
        state.genesis_path.clone(),
        Arc::new(control.clone()),
        Some(import_host(state)),
        Arc::new(AtomicBool::new(false)),
    )?;

    *current = Some(control.clone());
    Ok(info(&control))
}

/// Turns the opt-in LAN listener on or off. Binds `0.0.0.0:0` only while
/// enabled — the default is loopback-only — and serves the same routes with
/// the same per-launch token, so a phone that scanned the QR and the web
/// tab that pasted the loopback URL are the same trust decision. Starts the
/// loopback listener first if it is not running yet (the token lives there).
pub(crate) fn set_lan(state: &AppState, enabled: bool) -> std::io::Result<LocalApiInfo> {
    if state
        .local_api
        .lock()
        .expect("local api mutex poisoned")
        .is_none()
    {
        start(state)?;
    }
    let mut current = state.local_api.lock().expect("local api mutex poisoned");
    let control = current.as_mut().expect("started above");

    match (enabled, control.lan.as_ref()) {
        (true, Some(_)) | (false, None) => {}
        (false, Some(lan)) => {
            lan.stop.store(true, Ordering::SeqCst);
            control.lan = None;
        }
        (true, None) => {
            let listener = TcpListener::bind("0.0.0.0:0")?;
            let bind = listener.local_addr()?.to_string();
            let stop = Arc::new(AtomicBool::new(false));
            spawn_listener(
                listener,
                state.genesis.clone(),
                state.genesis_path.clone(),
                Arc::new(control.clone()),
                Some(import_host(state)),
                stop.clone(),
            )?;
            control.lan = Some(LanShare { bind, stop });
        }
    }
    Ok(info(control))
}

fn import_host(state: &AppState) -> Arc<ImportHost> {
    Arc::new(ImportHost {
        genesis: state.genesis.clone(),
        recording_output: Arc::clone(&state.recording_output),
        runtime: state.whisper_runtime_clone(),
    })
}

/// One accept loop for either bind. Non-blocking accept polled every 40 ms
/// (the `fungwire_server` / mobile gateway shape) so `stop` is honoured
/// promptly and the listener socket is released when the loop exits.
fn spawn_listener(
    listener: TcpListener,
    storage: Arc<genesis_block_native::Storage>,
    genesis_path: std::path::PathBuf,
    control: Arc<LocalApiControl>,
    host: Option<Arc<ImportHost>>,
    stop: Arc<AtomicBool>,
) -> std::io::Result<()> {
    listener.set_nonblocking(true)?;
    let in_flight = Arc::new(AtomicUsize::new(0));
    thread::spawn(move || {
        while !stop.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    // The accepted socket must block: the handler reads with
                    // a timeout and writes a whole response.
                    if stream.set_nonblocking(false).is_err() {
                        continue;
                    }
                    if in_flight.load(Ordering::SeqCst) >= MAX_IN_FLIGHT {
                        drop(stream);
                        continue;
                    }
                    in_flight.fetch_add(1, Ordering::SeqCst);
                    let storage = storage.clone();
                    let genesis_path = genesis_path.clone();
                    let control = control.clone();
                    let host = host.clone();
                    let slots = in_flight.clone();
                    thread::spawn(move || {
                        let _slot = SlotGuard(slots);
                        handle_stream(stream, &storage, &genesis_path, &control, host.as_deref());
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(40));
                }
                Err(_) => break,
            }
        }
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// HTTP plumbing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Request {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) query: BTreeMap<String, String>,
    /// Header names lower-cased; values trimmed.
    pub(crate) headers: BTreeMap<String, String>,
    /// Raw body; empty for every method but `POST`.
    pub(crate) body: Vec<u8>,
}

impl Request {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(String::as_str)
    }
}

#[derive(Debug)]
pub(crate) struct Response {
    pub(crate) status: &'static str,
    pub(crate) content_type: &'static str,
    pub(crate) body: Vec<u8>,
    pub(crate) extra_headers: Vec<(String, String)>,
}

impl Response {
    pub(crate) fn json(status: &'static str, value: Value) -> Self {
        Response {
            status,
            content_type: "application/json",
            body: value.to_string().into_bytes(),
            extra_headers: Vec::new(),
        }
    }

    fn empty(status: &'static str) -> Self {
        Response {
            status,
            content_type: "text/plain",
            body: Vec::new(),
            extra_headers: Vec::new(),
        }
    }
}

fn head_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

/// Reads the request head, then — for `POST` only — exactly `Content-Length`
/// bytes of body, capped at [`MAX_UPLOAD_BYTES`]. A body on any other
/// method is left unread; the router rejects those methods anyway. `Err`
/// carries the response to send instead (`400` for a malformed head,
/// `413` for an oversized upload).
fn read_request(stream: &mut TcpStream) -> Result<Request, Response> {
    let bad = || Response::json("400 Bad Request", json!({"error": "BAD_REQUEST"}));
    stream.set_read_timeout(Some(REQUEST_READ_TIMEOUT)).ok();
    let mut buffer = Vec::with_capacity(4096);
    let mut chunk = [0_u8; 4096];
    loop {
        if head_end(&buffer).is_some() {
            break;
        }
        if buffer.len() > MAX_REQUEST_HEAD {
            return Err(bad());
        }
        let read = stream.read(&mut chunk).map_err(|_| bad())?;
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
    }
    let end = head_end(&buffer).ok_or_else(bad)?;
    let mut request = parse_request(&String::from_utf8_lossy(&buffer[..end])).ok_or_else(bad)?;
    if request.method != "POST" {
        return Ok(request);
    }
    let length: usize = request
        .header("content-length")
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| {
            Response::json("411 Length Required", json!({"error": "LENGTH_REQUIRED"}))
        })?;
    let max_body = if request
        .path
        .starts_with(crate::meeting_task_manager::PREFIX)
    {
        crate::meeting_task_manager::MAX_REQUEST_BYTES
    } else {
        MAX_UPLOAD_BYTES
    };
    if length > max_body {
        return Err(Response::json(
            "413 Payload Too Large",
            json!({"error": "PAYLOAD_TOO_LARGE", "maxBytes": max_body}),
        ));
    }
    let mut body = buffer[end + 4..].to_vec();
    body.reserve(length.saturating_sub(body.len()));
    while body.len() < length {
        let read = stream.read(&mut chunk).map_err(|_| bad())?;
        if read == 0 {
            return Err(bad());
        }
        body.extend_from_slice(&chunk[..read]);
    }
    body.truncate(length);
    request.body = body;
    Ok(request)
}

pub(crate) fn parse_request(head: &str) -> Option<Request> {
    let mut lines = head.lines();
    let mut request_line = lines.next()?.split_whitespace();
    let method = request_line.next()?.to_ascii_uppercase();
    let target = request_line.next()?;
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, parse_query(query)),
        None => (target, BTreeMap::new()),
    };
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    Some(Request {
        method,
        path: path.to_string(),
        query,
        headers,
        body: Vec::new(),
    })
}

fn parse_query(query: &str) -> BTreeMap<String, String> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (percent_decode(key), percent_decode(value)),
            None => (percent_decode(pair), String::new()),
        })
        .collect()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => out.push(b' '),
            b'%' if index + 2 < bytes.len() => {
                // Work on bytes, not a `str` slice: the two characters after
                // `%` may not be ASCII, and slicing a `str` mid-codepoint panics.
                let decoded = std::str::from_utf8(&bytes[index + 1..index + 3])
                    .ok()
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok());
                match decoded {
                    Some(byte) => {
                        out.push(byte);
                        index += 2;
                    }
                    None => out.push(b'%'),
                }
            }
            byte => out.push(byte),
        }
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn write_response(stream: &mut TcpStream, response: Response, cors_origin: Option<&str>) {
    let mut head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n",
        response.status,
        response.content_type,
        response.body.len()
    );
    if let Some(origin) = cors_origin {
        head.push_str(&format!("Access-Control-Allow-Origin: {origin}\r\n"));
        head.push_str("Vary: Origin\r\n");
        head.push_str("Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n");
        head.push_str(
            "Access-Control-Allow-Headers: Authorization, Range, Content-Type, X-Fung-Filename\r\n",
        );
        head.push_str(
            "Access-Control-Expose-Headers: Content-Length, Content-Range, Accept-Ranges, X-Fung-Missing-Chunks\r\n",
        );
        // Chrome's Private Network Access / Local Network Access preflight:
        // a public https page reaching loopback must be explicitly allowed.
        head.push_str("Access-Control-Allow-Private-Network: true\r\n");
        head.push_str("Access-Control-Max-Age: 600\r\n");
    }
    for (name, value) in &response.extra_headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&response.body);
}

fn handle_stream(
    mut stream: TcpStream,
    storage: &genesis_block_native::Storage,
    genesis_path: &Path,
    control: &LocalApiControl,
    host: Option<&ImportHost>,
) {
    let request = match read_request(&mut stream) {
        Ok(request) => request,
        Err(response) => {
            write_response(&mut stream, response, None);
            return;
        }
    };
    let origin = request.header("origin").map(str::to_string);
    let cors = origin.as_deref().filter(|origin| origin_allowed(origin));
    let response = respond(
        &request,
        stream.local_addr().ok(),
        storage,
        genesis_path,
        control,
        host,
    );
    write_response(&mut stream, response, cors);
}

/// The listener-aware half of request handling: loopback-only paths are
/// refused when the connection arrived on a non-loopback local address (the
/// opt-in LAN listener), everything else goes to [`route`].
fn respond(
    request: &Request,
    local_addr: Option<std::net::SocketAddr>,
    storage: &genesis_block_native::Storage,
    genesis_path: &Path,
    control: &LocalApiControl,
    host: Option<&ImportHost>,
) -> Response {
    let loopback_only = request
        .path
        .starts_with(crate::meeting_task_manager::PREFIX)
        || is_contract_read_path(&request.path);
    if loopback_only && !integration_loopback(local_addr) {
        Response::json("403 Forbidden", json!({"error":"LOOPBACK_REQUIRED"}))
    } else {
        route(request, storage, genesis_path, control, host)
    }
}

fn integration_loopback(address: Option<std::net::SocketAddr>) -> bool {
    address.is_some_and(|address| address.ip().is_loopback())
}

// ---------------------------------------------------------------------------
// Policy: who may talk to this, and from where
// ---------------------------------------------------------------------------

/// Whether a browser `Origin` may read responses. Exact match against the
/// production web origin(s), plus any `http(s)://localhost` or
/// `http(s)://127.0.0.1` origin on any port for local development.
pub(crate) fn origin_allowed(origin: &str) -> bool {
    if WEB_ORIGINS.contains(&origin) {
        return true;
    }
    if let Ok(extra) = std::env::var("FUNG_WEB_ORIGINS") {
        if extra
            .split(',')
            .map(str::trim)
            .any(|allowed| allowed == origin)
        {
            return true;
        }
    }
    let Some(rest) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    let host = rest.split(':').next().unwrap_or("");
    host == "localhost" || host == "127.0.0.1"
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0_u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Bearer header for `fetch`, `?token=` for `<audio src>`; either proves the
/// caller was handed the connect URL.
pub(crate) fn authorized(request: &Request, token: &str) -> bool {
    let header = request
        .header("authorization")
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim);
    let query = request.query.get("token").map(String::as_str);
    header.is_some_and(|value| constant_time_eq(value, token))
        || query.is_some_and(|value| constant_time_eq(value, token))
}

// ---------------------------------------------------------------------------
// Routes
// ---------------------------------------------------------------------------

pub(crate) fn route(
    request: &Request,
    storage: &genesis_block_native::Storage,
    genesis_path: &Path,
    control: &LocalApiControl,
    host: Option<&ImportHost>,
) -> Response {
    if request.method == "OPTIONS" {
        return Response::empty("204 No Content");
    }
    if request
        .path
        .starts_with(crate::meeting_task_manager::PREFIX)
    {
        // The new connector uses a bearer header; credentials never belong in its URLs.
        let header = request
            .header("authorization")
            .and_then(|v| v.strip_prefix("Bearer "));
        if !header.is_some_and(|v| constant_time_eq(v.trim(), &control.token)) {
            return Response::json("401 Unauthorized", json!({"error":"AUTH_REQUIRED"}));
        }
        return crate::meeting_task_manager::route(request, storage, genesis_path);
    }
    if request.method == "POST" {
        if request.path != "/recordings/import" {
            return Response::json("404 Not Found", json!({"error": "NOT_FOUND"}));
        }
        if !authorized(request, &control.token) {
            return Response::json("401 Unauthorized", json!({"error": "AUTH_REQUIRED"}));
        }
        return import_recording(request, storage, host);
    }
    if request.method != "GET" {
        return Response::json(
            "405 Method Not Allowed",
            json!({"error": "METHOD_NOT_ALLOWED"}),
        );
    }
    // The phone page is token-less by design: it contains no secret, and
    // every request it makes is gated like any other client's.
    if request.path == "/" || request.path == "/index.html" {
        return Response {
            status: "200 OK",
            content_type: "text/html; charset=utf-8",
            body: PHONE_PAGE.as_bytes().to_vec(),
            extra_headers: vec![
                ("X-Content-Type-Options".to_string(), "nosniff".to_string()),
                ("Referrer-Policy".to_string(), "no-referrer".to_string()),
            ],
        };
    }
    // `/health` predates the token and stays open: it is how an operator
    // checks the process is alive before they have a connect URL.
    if request.path == "/health" {
        return Response::json(
            "200 OK",
            json!({
                "app": "FUNG",
                "version": env!("CARGO_PKG_VERSION"),
                "databasePath": genesis_path.display().to_string(),
                "storageAuthority": "GenesisBlockDB signed WAL",
                "stableFrontier": storage.stable_frontier()
            }),
        );
    }
    if !authorized(request, &control.token) {
        return Response::json("401 Unauthorized", json!({"error": "AUTH_REQUIRED"}));
    }
    if is_contract_read_path(&request.path) {
        // Credentials never belong in these URLs: header only.
        let header = request
            .header("authorization")
            .and_then(|v| v.strip_prefix("Bearer "));
        if !header.is_some_and(|v| constant_time_eq(v.trim(), &control.token)) {
            return Response::json("401 Unauthorized", json!({"error": "AUTH_REQUIRED"}));
        }
    }
    if let Some(response) = contract_read_route(request, storage) {
        return response;
    }
    if request.path == "/recordings" {
        return match list_recordings(storage) {
            Ok(value) => Response::json("200 OK", value),
            Err(error) => Response::json(
                "500 Internal Server Error",
                json!({"error": "LEDGER_READ_FAILED", "detail": error}),
            ),
        };
    }
    if let Some(job_id) = request
        .path
        .strip_prefix("/jobs/")
        .filter(|id| !id.is_empty() && !id.contains('/'))
    {
        return match crate::job_by_id(storage, job_id) {
            Ok(job) => Response::json("200 OK", json!({"job": job})),
            Err(crate::AppError::InvalidInput(detail)) => Response::json(
                "404 Not Found",
                json!({"error": "NOT_FOUND", "detail": detail}),
            ),
            Err(error) => Response::json(
                "500 Internal Server Error",
                json!({"error": "LEDGER_READ_FAILED", "detail": error.to_string()}),
            ),
        };
    }
    if let Some(recording_id) = request
        .path
        .strip_prefix("/recordings/")
        .and_then(|rest| rest.strip_suffix("/transcript"))
        .filter(|id| !id.is_empty() && !id.contains('/'))
    {
        return transcript(storage, recording_id);
    }
    if let Some(recording_id) = request
        .path
        .strip_prefix("/recordings/")
        .and_then(|rest| rest.strip_suffix("/audio"))
        .filter(|id| !id.is_empty() && !id.contains('/'))
    {
        let channel = request.query.get("channel").map(String::as_str);
        return match build_audio(storage, recording_id, channel) {
            Ok(audio) => serve_bytes(audio, request.header("range")),
            Err(AudioError::NotFound(detail)) => Response::json(
                "404 Not Found",
                json!({"error": "NOT_FOUND", "detail": detail}),
            ),
            Err(AudioError::Unsupported(detail)) => Response::json(
                "415 Unsupported Media Type",
                json!({"error": "UNSUPPORTED_AUDIO", "detail": detail}),
            ),
            Err(AudioError::Internal(detail)) => Response::json(
                "500 Internal Server Error",
                json!({"error": "AUDIO_READ_FAILED", "detail": detail}),
            ),
        };
    }
    Response::json(
        "404 Not Found",
        json!({
            "error": "NOT_FOUND",
            "available": [
                "/health",
                "/recordings",
                "/recordings/{id}/audio?channel=mic|system|file",
                "/recordings/{id}/transcript",
                "/jobs/{id}",
                "/projects",
                "/jobs?project_id=&status=&type=",
                "/transcripts/{project_id}",
                "/summaries/{project_id}",
                "POST /recordings/import"
            ]
        }),
    )
}

// ---------------------------------------------------------------------------
// Contract read routes (contracts/local-api-v1.yaml)
// ---------------------------------------------------------------------------
//
// Read-only routes the local API contract defines and `fung-cli` reads. They
// sit behind the same per-launch token as every other route and, matching the
// contract's "loopback-only" scope, are refused on the opt-in LAN listener
// (see `handle_stream`). Bodies carry only the fields the contract types
// list, in the contract's snake_case names.

/// Whether `path` is one of the contract read routes kept off the LAN
/// listener. `/jobs/{id}` predates them and keeps its existing behaviour.
pub(crate) fn is_contract_read_path(path: &str) -> bool {
    path == "/projects"
        || path == "/jobs"
        || path.starts_with("/transcripts/")
        || path.starts_with("/summaries/")
}

fn single_segment<'a>(path: &'a str, prefix: &str) -> Option<&'a str> {
    path.strip_prefix(prefix)
        .filter(|id| !id.is_empty() && !id.contains('/'))
}

fn ledger_failed(detail: impl ToString) -> Response {
    Response::json(
        "500 Internal Server Error",
        json!({"error": "LEDGER_READ_FAILED", "detail": detail.to_string()}),
    )
}

fn project_not_found() -> Response {
    Response::json(
        "404 Not Found",
        json!({"error": "NOT_FOUND", "detail": "project not found"}),
    )
}

/// Dispatches the contract read routes; `None` when `request` is not one.
fn contract_read_route(
    request: &Request,
    storage: &genesis_block_native::Storage,
) -> Option<Response> {
    if request.path == "/projects" {
        return Some(match list_projects(storage) {
            Ok(items) => Response::json("200 OK", json!({ "items": items })),
            Err(error) => ledger_failed(error),
        });
    }
    if request.path == "/jobs" {
        let filter = |key: &str| request.query.get(key).filter(|value| !value.is_empty());
        let (project_id, status, job_type) =
            (filter("project_id"), filter("status"), filter("type"));
        if status.is_some_and(|value| !JOB_STATUSES.contains(&value.as_str())) {
            return Some(invalid_filter("status"));
        }
        if job_type.is_some_and(|value| !JOB_TYPES.contains(&value.as_str())) {
            return Some(invalid_filter("type"));
        }
        return Some(match crate::all_jobs_newest_first(storage) {
            Ok(jobs) => {
                let items: Vec<Value> = jobs
                    .iter()
                    .filter(|job| project_id.is_none_or(|id| &job.project_id == id))
                    .filter(|job| status.is_none_or(|value| &job.status == value))
                    .filter(|job| job_type.is_none_or(|value| &job.job_type == value))
                    .take(JOB_LIST_LIMIT)
                    .map(contract_job)
                    .collect();
                Response::json("200 OK", json!({ "items": items }))
            }
            Err(error) => ledger_failed(error),
        });
    }
    if request.path.starts_with("/transcripts/") {
        let Some(project_id) = single_segment(&request.path, "/transcripts/") else {
            return Some(Response::json(
                "404 Not Found",
                json!({"error": "NOT_FOUND"}),
            ));
        };
        return Some(project_transcript(storage, project_id));
    }
    if request.path.starts_with("/summaries/") {
        let Some(project_id) = single_segment(&request.path, "/summaries/") else {
            return Some(Response::json(
                "404 Not Found",
                json!({"error": "NOT_FOUND"}),
            ));
        };
        return Some(project_summaries(storage, project_id));
    }
    None
}

fn project_exists(
    storage: &genesis_block_native::Storage,
    project_id: &str,
) -> Result<bool, String> {
    Ok(!genesis_adapter::query(
        storage,
        "projects",
        &["id"],
        vec![genesis_adapter::eq("projects", "id", json!(project_id))],
        1,
    )?
    .is_empty())
}

/// `Project[]`, most recently updated first (the desktop list's order).
fn list_projects(storage: &genesis_block_native::Storage) -> Result<Vec<Value>, String> {
    let mut rows = genesis_adapter::query_all(
        storage,
        "projects",
        &[
            "id",
            "name",
            "storage_path",
            "created_at",
            "updated_at",
            "active_recording_id",
        ],
        vec![],
    )?;
    rows.sort_by(|a, b| {
        (
            str_col(b, "projects", "updated_at"),
            str_col(b, "projects", "created_at"),
        )
            .cmp(&(
                str_col(a, "projects", "updated_at"),
                str_col(a, "projects", "created_at"),
            ))
    });
    Ok(rows
        .iter()
        .filter_map(|row| {
            Some(json!({
                "id": str_col(row, "projects", "id")?,
                "name": str_col(row, "projects", "name").unwrap_or_default(),
                "storage_path": str_col(row, "projects", "storage_path").unwrap_or_default(),
                "created_at": str_col(row, "projects", "created_at"),
                "updated_at": str_col(row, "projects", "updated_at"),
                "active_recording_id": str_col(row, "projects", "active_recording_id"),
            }))
        })
        .collect())
}

/// Newest jobs `GET /jobs` returns after filtering, in the desktop list's
/// order (newest `created_at` first).
pub(crate) const JOB_LIST_LIMIT: usize = 500;

/// `JobStatus` from the contract; the ledger's CHECK list is the same.
const JOB_STATUSES: &[&str] = &[
    "queued",
    "running",
    "paused",
    "completed",
    "failed",
    "retrying",
    "cancelled",
];

/// Job types the ledger can hold: the contract's `JobType` plus the types the
/// desktop added since (`zoom.import`, `graph.build`, `transcript.retry`,
/// `voice.identity.enroll`).
const JOB_TYPES: &[&str] = &[
    "recording.capture",
    "recording.recover",
    "audio.cleanup",
    "audio.separate",
    "transcript.transcribe",
    "transcript.diarize",
    "transcript.retry",
    "summary.generate",
    "intent.infer",
    "export.render",
    "zoom.import",
    "graph.build",
    "voice.identity.enroll",
];

/// Marker that replaces a redacted `input_refs` entry in `GET /jobs`.
pub(crate) const REDACTED_SOURCE: &str = "redacted:source";

fn invalid_filter(name: &str) -> Response {
    Response::json(
        "400 Bad Request",
        json!({"error": "INVALID_FILTER", "detail": format!("unknown {name} filter value")}),
    )
}

/// `GET /jobs` lists every job in one call, so its `input_refs` are narrowed
/// to opaque references. Import jobs store the raw source path, and URL
/// ingest stores the URL, which can be a signed URL carrying a secret
/// (`create_import_job`). Before the list route a caller needed a job id to
/// see one; `/jobs/{id}` still returns refs unchanged.
///
/// Kept: UUID-shaped ids and `transcription-mode:` refs. Dropped, as the
/// product MCP does: `enrollment:` refs (a voice enrollment subject). Every
/// other value becomes [`REDACTED_SOURCE`].
pub(crate) fn redact_input_refs(refs: &[String]) -> Vec<String> {
    refs.iter()
        .filter(|value| !value.starts_with(crate::job_engine::ENROLLMENT_INPUT_PREFIX))
        .map(|value| {
            if value.starts_with("transcription-mode:") || Uuid::parse_str(value).is_ok() {
                value.clone()
            } else {
                REDACTED_SOURCE.to_string()
            }
        })
        .collect()
}

fn contract_job(job: &crate::Job) -> Value {
    json!({
        "id": job.id,
        "project_id": job.project_id,
        "type": job.job_type,
        "status": job.status,
        "progress": job.progress,
        "input_refs": redact_input_refs(&job.input_refs),
        "output_refs": redact_input_refs(&job.output_refs),
        "provider_id": job.provider_id,
        "error_code": job.error_code,
        "error_message": redact_error_message(job.error_message.as_deref()),
        "started_at": job.started_at,
        "finished_at": job.finished_at,
    })
}

/// Error text may quote the source path or a signed URL the job failed on;
/// the bulk list withholds any message that looks like it carries one.
fn redact_error_message(message: Option<&str>) -> Option<String> {
    message.map(|text| {
        if text.contains("://") || text.contains('/') || text.contains('\\') {
            REDACTED_SOURCE.to_string()
        } else {
            text.to_string()
        }
    })
}

/// `speakers` and `segments` for every recording in the project, oldest
/// recording first, each read through the recording-scoped `transcript_view`.
fn project_transcript(storage: &genesis_block_native::Storage, project_id: &str) -> Response {
    match project_exists(storage, project_id) {
        Ok(true) => {}
        Ok(false) => return project_not_found(),
        Err(error) => return ledger_failed(error),
    }
    let speakers = match genesis_adapter::query_all(
        storage,
        "speakers",
        &["id", "project_id", "key", "display_name", "confidence"],
        vec![genesis_adapter::eq(
            "speakers",
            "project_id",
            json!(project_id),
        )],
    ) {
        Ok(rows) => rows
            .iter()
            .filter_map(|row| {
                Some(json!({
                    "id": str_col(row, "speakers", "id")?,
                    "project_id": project_id,
                    "key": str_col(row, "speakers", "key").unwrap_or_default(),
                    "display_name": str_col(row, "speakers", "display_name").unwrap_or_default(),
                    "confidence": row.get("speakers.confidence").and_then(Value::as_f64),
                }))
            })
            .collect::<Vec<_>>(),
        Err(error) => return ledger_failed(error),
    };
    let mut recordings = match genesis_adapter::query_all(
        storage,
        "recordings",
        &["id", "created_at"],
        vec![genesis_adapter::eq(
            "recordings",
            "project_id",
            json!(project_id),
        )],
    ) {
        Ok(rows) => rows,
        Err(error) => return ledger_failed(error),
    };
    recordings.sort_by(|a, b| {
        str_col(a, "recordings", "created_at").cmp(&str_col(b, "recordings", "created_at"))
    });
    let mut segments = Vec::new();
    for recording_id in recordings
        .iter()
        .filter_map(|row| str_col(row, "recordings", "id"))
    {
        match crate::transcript_view(storage, project_id, &recording_id) {
            Ok(view) => segments.extend(view.segments.iter().map(|segment| {
                json!({
                    "id": segment.id,
                    "project_id": segment.project_id,
                    "recording_id": segment.recording_id,
                    "speaker_id": segment.speaker_id,
                    "start_ms": segment.start_ms,
                    "end_ms": segment.end_ms,
                    "text": segment.text,
                    "confidence": segment.confidence,
                })
            })),
            Err(error) => return ledger_failed(error),
        }
    }
    Response::json(
        "200 OK",
        json!({ "speakers": speakers, "segments": segments }),
    )
}

/// `Summary[]` for the project, newest first.
fn project_summaries(storage: &genesis_block_native::Storage, project_id: &str) -> Response {
    match project_exists(storage, project_id) {
        Ok(true) => {}
        Ok(false) => return project_not_found(),
        Err(error) => return ledger_failed(error),
    }
    let mut rows = match genesis_adapter::query_all(
        storage,
        "summaries",
        &[
            "id",
            "kind",
            "content",
            "evidence_refs_json",
            "model_run_id",
            "created_at",
        ],
        vec![genesis_adapter::eq(
            "summaries",
            "project_id",
            json!(project_id),
        )],
    ) {
        Ok(rows) => rows,
        Err(error) => return ledger_failed(error),
    };
    rows.sort_by(|a, b| {
        str_col(b, "summaries", "created_at").cmp(&str_col(a, "summaries", "created_at"))
    });
    let items: Vec<Value> = rows
        .iter()
        .filter_map(|row| {
            // Stored as a JSON array; older rows may hold it as JSON text.
            let evidence_refs = match row.get("summaries.evidence_refs_json") {
                Some(Value::Array(items)) => Value::Array(items.clone()),
                Some(Value::String(text)) => serde_json::from_str(text).unwrap_or(json!([])),
                _ => json!([]),
            };
            Some(json!({
                "id": str_col(row, "summaries", "id")?,
                "project_id": project_id,
                "kind": str_col(row, "summaries", "kind").unwrap_or_default(),
                "content": str_col(row, "summaries", "content").unwrap_or_default(),
                "evidence_refs": evidence_refs,
                "model_run_id": str_col(row, "summaries", "model_run_id").unwrap_or_default(),
            }))
        })
        .collect();
    Response::json("200 OK", json!({ "items": items }))
}

// ---------------------------------------------------------------------------
// Upload → import → transcript
// ---------------------------------------------------------------------------

/// File extension for an uploaded body, from its `Content-Type`. The worker
/// decodes by content, not by name, so an unknown type still transcribes;
/// the extension only keeps the stored file recognisable.
pub(crate) fn upload_extension(content_type: Option<&str>) -> &'static str {
    let container = content_type
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    match container.as_str() {
        "audio/webm" | "video/webm" => "webm",
        "audio/mp4" | "audio/x-m4a" | "audio/aac" => "m4a",
        "audio/ogg" | "audio/opus" => "ogg",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "wav",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/flac" => "flac",
        _ => "bin",
    }
}

/// A display name for the project the upload lands in, from the optional
/// `X-Fung-Filename` header: the stem, restricted to characters that are
/// harmless in a project name and a log line. Empty → a dated default.
pub(crate) fn upload_project_name(filename: Option<&str>) -> String {
    let stem = filename
        .map(|name| name.rsplit(['/', '\\']).next().unwrap_or(name))
        .map(|name| name.rsplit_once('.').map(|(stem, _)| stem).unwrap_or(name))
        .map(|stem| {
            stem.chars()
                .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
                .take(80)
                .collect::<String>()
        })
        .map(|stem| stem.trim().to_string())
        .filter(|stem| !stem.is_empty());
    stem.unwrap_or_else(|| format!("Web recording {}", crate::now()))
}

fn import_recording(
    request: &Request,
    storage: &genesis_block_native::Storage,
    host: Option<&ImportHost>,
) -> Response {
    let Some(host) = host else {
        return Response::json(
            "503 Service Unavailable",
            json!({"error": "IMPORT_UNAVAILABLE", "detail": "this listener has no transcription runtime"}),
        );
    };
    if request.body.is_empty() {
        return Response::json("400 Bad Request", json!({"error": "EMPTY_BODY"}));
    }
    let recording_id = Uuid::new_v4().to_string();
    let extension = upload_extension(request.header("content-type"));
    let name = upload_project_name(request.header("x-fung-filename"));
    let output_root = match host
        .recording_output
        .lock()
        .expect("recording output mutex poisoned")
        .ensure_current_writable()
    {
        Ok(path) => path,
        Err(error) => {
            return Response::json(
                "503 Service Unavailable",
                json!({"error": "OUTPUT_UNAVAILABLE", "detail": error}),
            )
        }
    };
    // Twice the upload: the file written here is copied into the project.
    if let Err(detail) =
        crate::disk_guard::ensure_room_for(&output_root, 2 * request.body.len() as u64)
    {
        return Response::json(
            "507 Insufficient Storage",
            json!({"error": "DISK_FULL", "detail": detail}),
        );
    }
    let directory = output_root.join("imports").join("web");
    let path = directory.join(format!("{recording_id}.{extension}"));
    if let Err(error) = fs::create_dir_all(&directory).and_then(|_| fs::write(&path, &request.body))
    {
        return Response::json(
            "500 Internal Server Error",
            json!({"error": "WRITE_FAILED", "detail": error.to_string()}),
        );
    }
    let path_string = path.display().to_string();
    let project_id = match crate::create_project_named(storage, &output_root, &name) {
        Ok(id) => id,
        Err(error) => {
            return Response::json(
                "500 Internal Server Error",
                json!({"error": "LEDGER_WRITE_FAILED", "detail": error.to_string()}),
            )
        }
    };
    let job = match crate::create_import_job(&host.genesis, &project_id, &path_string) {
        Ok(job) => job,
        Err(error) => {
            return Response::json(
                "500 Internal Server Error",
                json!({"error": "LEDGER_WRITE_FAILED", "detail": error.to_string()}),
            )
        }
    };

    let genesis = host.genesis.clone();
    let runtime = host.runtime.clone();
    let job_id = job.id.clone();
    let worker_project = project_id.clone();
    let worker_recording = recording_id.clone();
    thread::spawn(move || {
        crate::run_import_pipeline_as(
            &genesis,
            &runtime,
            &worker_project,
            &job_id,
            "web-import",
            &path_string,
            Path::new(&path_string),
            crate::ImportProgress::whole_job(),
            &worker_recording,
        );
    });

    Response::json(
        "202 Accepted",
        json!({
            "jobId": job.id,
            "projectId": project_id,
            "recordingId": recording_id,
            "bytes": request.body.len(),
            "extension": extension,
        }),
    )
}

/// The recording's transcript segments, resolved through its own project
/// so the project-scoped read (`transcript_view`) applies unchanged.
fn transcript(storage: &genesis_block_native::Storage, recording_id: &str) -> Response {
    let project_id = match genesis_adapter::query(
        storage,
        "recordings",
        &["project_id"],
        vec![genesis_adapter::eq("recordings", "id", json!(recording_id))],
        1,
    ) {
        Ok(rows) => rows
            .into_iter()
            .next()
            .and_then(|row| str_col(&row, "recordings", "project_id")),
        Err(error) => {
            return Response::json(
                "500 Internal Server Error",
                json!({"error": "LEDGER_READ_FAILED", "detail": error}),
            )
        }
    };
    let Some(project_id) = project_id else {
        return Response::json("404 Not Found", json!({"error": "NOT_FOUND"}));
    };
    match crate::transcript_view(storage, &project_id, recording_id) {
        Ok(view) => Response::json(
            "200 OK",
            json!({"projectId": project_id, "recordingId": recording_id, "transcript": view}),
        ),
        Err(crate::AppError::InvalidInput(detail)) => Response::json(
            "404 Not Found",
            json!({"error": "NOT_FOUND", "detail": detail}),
        ),
        Err(error) => Response::json(
            "500 Internal Server Error",
            json!({"error": "LEDGER_READ_FAILED", "detail": error.to_string()}),
        ),
    }
}

// ---------------------------------------------------------------------------
// Ledger reads
// ---------------------------------------------------------------------------

fn str_col(row: &Value, table: &str, column: &str) -> Option<String> {
    row.get(format!("{table}.{column}"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn int_col(row: &Value, table: &str, column: &str) -> Option<i64> {
    let value = row.get(format!("{table}.{column}"))?;
    value
        .as_i64()
        .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Desktop live capture writes one WAV per channel per slice as
/// `{channel}-{seq:05}.wav` (`live_meeting::cut_chunk`). Anything that does
/// not follow that naming is a whole-file source (an import) and is served
/// as-is under the pseudo-channel `file`.
pub(crate) fn channel_of(path: &str) -> &'static str {
    let name = file_name(path);
    if name.starts_with("mic-") && name.ends_with(".wav") {
        "mic"
    } else if name.starts_with("system-") && name.ends_with(".wav") {
        "system"
    } else {
        "file"
    }
}

/// The per-channel ordinal from `{channel}-{seq:05}.wav`, when present.
pub(crate) fn chunk_ordinal(path: &str) -> Option<u32> {
    let name = file_name(path);
    let stem = name.strip_suffix(".wav")?;
    let (_, ordinal) = stem.rsplit_once('-')?;
    ordinal.parse().ok()
}

pub(crate) fn channels_of(paths: &[String]) -> Vec<String> {
    ["mic", "system", "file"]
        .into_iter()
        .filter(|channel| paths.iter().any(|path| channel_of(path) == *channel))
        .map(str::to_string)
        .collect()
}

pub(crate) fn list_recordings(storage: &genesis_block_native::Storage) -> Result<Value, String> {
    let projects = genesis_adapter::query_all(storage, "projects", &["id", "name"], vec![])?;
    let names: BTreeMap<String, String> = projects
        .iter()
        .filter_map(|row| {
            Some((
                str_col(row, "projects", "id")?,
                str_col(row, "projects", "name")?,
            ))
        })
        .collect();

    let chunks = genesis_adapter::query_all(
        storage,
        "audio_chunks",
        &["recording_id", "file_path"],
        vec![],
    )?;
    let mut paths_by_recording: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in &chunks {
        if let (Some(recording_id), Some(path)) = (
            str_col(row, "audio_chunks", "recording_id"),
            str_col(row, "audio_chunks", "file_path"),
        ) {
            paths_by_recording
                .entry(recording_id)
                .or_default()
                .push(path);
        }
    }

    let mut recordings = genesis_adapter::query_all(
        storage,
        "recordings",
        &[
            "id",
            "project_id",
            "source",
            "status",
            "duration_ms",
            "created_at",
            "language",
        ],
        vec![],
    )?;
    // Newest first; `created_at` is RFC 3339 so lexical order is time order.
    recordings.sort_by(|a, b| {
        str_col(b, "recordings", "created_at").cmp(&str_col(a, "recordings", "created_at"))
    });

    let list: Vec<Value> = recordings
        .iter()
        .filter_map(|row| {
            let id = str_col(row, "recordings", "id")?;
            let project_id = str_col(row, "recordings", "project_id").unwrap_or_default();
            let paths = paths_by_recording
                .get(&id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let source = str_col(row, "recordings", "source");
            let channels = if matches!(
                source.as_deref(),
                Some("routed_endpoint" | "routed_endpoint_pending")
            ) {
                Vec::new()
            } else {
                channels_of(paths)
            };
            Some(json!({
                "id": id,
                "projectId": project_id,
                "projectName": names.get(&project_id),
                "source": source,
                "status": str_col(row, "recordings", "status"),
                "durationMs": int_col(row, "recordings", "duration_ms").unwrap_or(0),
                "createdAt": str_col(row, "recordings", "created_at"),
                "language": str_col(row, "recordings", "language"),
                "channels": channels,
                "chunkCount": paths.len(),
            }))
        })
        .collect();

    Ok(json!({ "recordings": list }))
}

// ---------------------------------------------------------------------------
// Audio assembly
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub(crate) enum AudioError {
    NotFound(String),
    Unsupported(String),
    Internal(String),
}

#[derive(Debug)]
pub(crate) struct Audio {
    pub(crate) bytes: Vec<u8>,
    pub(crate) mime: &'static str,
    /// Chunks the ledger lists that are not on disk. Reported in a response
    /// header rather than failing the whole playback: the user hears what
    /// survived and can run the integrity check to learn what did not.
    pub(crate) missing_chunks: usize,
}

pub(crate) fn mime_for(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .as_deref()
    {
        Some("wav") => "audio/wav",
        Some("m4a") | Some("mp4") | Some("aac") => "audio/mp4",
        Some("webm") => "audio/webm",
        Some("mp3") => "audio/mpeg",
        Some("ogg") | Some("opus") => "audio/ogg",
        Some("flac") => "audio/flac",
        _ => "application/octet-stream",
    }
}

/// Assembles one playable stream for a recording. Desktop live captures are
/// stitched from their per-channel WAV slices in order; whole-file imports
/// are returned as the file on disk.
///
/// The stitched WAV is built in memory. An hour of 48 kHz mono is ~345 MB,
/// which a desktop tolerates for a same-machine playback; if this ever serves
/// more than one browser tab at a time it should stream instead.
pub(crate) fn build_audio(
    storage: &genesis_block_native::Storage,
    recording_id: &str,
    channel: Option<&str>,
) -> Result<Audio, AudioError> {
    let rows = genesis_adapter::query(
        storage,
        "recordings",
        &["id", "project_id", "source"],
        vec![genesis_adapter::eq("recordings", "id", json!(recording_id))],
        1,
    )
    .map_err(AudioError::Internal)?;
    let row = rows
        .first()
        .ok_or_else(|| AudioError::NotFound("recording not found".to_string()))?;
    crate::routed_media_access::require_legacy_media_source(storage, recording_id)
        .map_err(AudioError::Unsupported)?;
    let project_id = str_col(row, "recordings", "project_id").unwrap_or_default();

    let project_rows = genesis_adapter::query(
        storage,
        "projects",
        &["id", "storage_path"],
        vec![genesis_adapter::eq("projects", "id", json!(project_id))],
        1,
    )
    .map_err(AudioError::Internal)?;
    let project_storage = project_rows
        .first()
        .and_then(|row| str_col(row, "projects", "storage_path"))
        .unwrap_or_default();
    let root = Path::new(&project_storage);

    let chunk_rows = genesis_adapter::query_all(
        storage,
        "audio_chunks",
        &["file_path", "sequence_no"],
        vec![genesis_adapter::eq(
            "audio_chunks",
            "recording_id",
            json!(recording_id),
        )],
    )
    .map_err(AudioError::Internal)?;
    let chunks: Vec<(i64, String)> = chunk_rows
        .iter()
        .filter_map(|row| {
            Some((
                int_col(row, "audio_chunks", "sequence_no").unwrap_or(0),
                str_col(row, "audio_chunks", "file_path")?,
            ))
        })
        .collect();
    if chunks.is_empty() {
        return Err(AudioError::NotFound(
            "recording has no audio chunks".to_string(),
        ));
    }

    let paths: Vec<String> = chunks.iter().map(|(_, path)| path.clone()).collect();
    let available = channels_of(&paths);
    let channel = match channel {
        Some(channel) => channel.to_string(),
        None => available
            .first()
            .cloned()
            .ok_or_else(|| AudioError::NotFound("no playable channel".to_string()))?,
    };
    if !available.contains(&channel) {
        return Err(AudioError::NotFound(format!(
            "channel {channel} not present; available: {}",
            available.join(",")
        )));
    }

    if channel == "file" {
        let (_, recorded) = chunks
            .iter()
            .find(|(_, path)| channel_of(path) == "file")
            .expect("channel presence was checked above");
        // Recorded paths are data. `resolve_chunk_path` refuses to follow one
        // that climbs out of the project directory.
        let resolved = audio_custody::resolve_chunk_path(root, recorded)
            .ok_or_else(|| AudioError::NotFound("audio file is not on disk".to_string()))?;
        let bytes = fs::read(&resolved).map_err(|error| AudioError::Internal(error.to_string()))?;
        return Ok(Audio {
            mime: mime_for(&resolved),
            bytes,
            missing_chunks: 0,
        });
    }

    let mut selected: Vec<(u32, String)> = chunks
        .into_iter()
        .filter(|(_, path)| channel_of(path) == channel)
        .map(|(sequence_no, path)| {
            (
                chunk_ordinal(&path).unwrap_or(sequence_no.max(0) as u32),
                path,
            )
        })
        .collect();
    selected.sort_by_key(|(ordinal, _)| *ordinal);
    stitch_wav(root, &selected)
}

fn stitch_wav(root: &Path, chunks: &[(u32, String)]) -> Result<Audio, AudioError> {
    let mut cursor = Cursor::new(Vec::new());
    let missing_chunks = stitch_wav_into(root, chunks, &mut cursor, MAX_WAV_DATA_BYTES)?;
    Ok(Audio {
        bytes: cursor.into_inner(),
        mime: "audio/wav",
        missing_chunks,
    })
}

/// The most audio one WAV file can declare: its size fields are 32 bits wide.
/// About 12 hours of one 48 kHz channel. The margin covers the header.
pub(crate) const MAX_WAV_DATA_BYTES: u64 = u32::MAX as u64 - 1024;

/// Writes the chunks as one WAV and returns how many were missing on disk.
///
/// The PCM is copied through, never collected, so the length of a meeting
/// costs disk space and not memory.
pub(crate) fn stitch_wav_into(
    root: &Path,
    chunks: &[(u32, String)],
    output: &mut (impl Write + Seek),
    max_pcm_bytes: u64,
) -> Result<usize, AudioError> {
    let internal = |error: std::io::Error| AudioError::Internal(error.to_string());
    let mut format: Option<(hound::WavSpec, Vec<u8>)> = None;
    let mut data_bytes = 0u64;
    let mut missing_chunks = 0;

    for (_, recorded) in chunks {
        let Some(path) = audio_custody::resolve_chunk_path(root, recorded) else {
            missing_chunks += 1;
            continue;
        };
        let reader = hound::WavReader::open(&path)
            .map_err(|error| AudioError::Internal(format!("{}: {error}", path.display())))?;
        let this = reader.spec();
        if this.bits_per_sample != 16 || this.sample_format != hound::SampleFormat::Int {
            return Err(AudioError::Unsupported(format!(
                "{} is not 16-bit integer PCM",
                path.display()
            )));
        }
        match &format {
            None => {
                let header = empty_wav_header(this)?;
                output.write_all(&header).map_err(internal)?;
                format = Some((this, header));
            }
            Some((first, _))
                if first.sample_rate != this.sample_rate || first.channels != this.channels =>
            {
                return Err(AudioError::Unsupported(format!(
                    "{} does not match the recording's format",
                    path.display()
                )));
            }
            Some(_) => {}
        }
        // `len` counts the samples of every channel, two bytes each. The
        // reader hands the file back positioned on the first of them.
        let expected = u64::from(reader.len()) * 2;
        data_bytes += expected;
        if data_bytes > max_pcm_bytes {
            return Err(AudioError::Unsupported(
                "audio is longer than one WAV file can hold (4 GiB)".into(),
            ));
        }
        let copied =
            std::io::copy(&mut reader.into_inner().take(expected), output).map_err(internal)?;
        if copied != expected {
            return Err(AudioError::Internal(format!(
                "{} ends before its declared length",
                path.display()
            )));
        }
    }

    let (_, header) = format.ok_or_else(|| {
        AudioError::NotFound(format!("none of the {} chunks are on disk", chunks.len()))
    })?;
    let header_bytes = header.len() as u64;
    // Both fit: `data_bytes` is at most MAX_WAV_DATA_BYTES.
    let riff_size = (header_bytes - 8 + data_bytes) as u32;
    output.seek(SeekFrom::Start(4)).map_err(internal)?;
    output
        .write_all(&riff_size.to_le_bytes())
        .map_err(internal)?;
    output
        .seek(SeekFrom::Start(header_bytes - 4))
        .map_err(internal)?;
    output
        .write_all(&(data_bytes as u32).to_le_bytes())
        .map_err(internal)?;
    output.flush().map_err(internal)?;
    Ok(missing_chunks)
}

/// The header `hound` writes for this format, with no audio in it. It ends
/// with the size of the data that follows.
fn empty_wav_header(spec: hound::WavSpec) -> Result<Vec<u8>, AudioError> {
    let mut header = Cursor::new(Vec::new());
    hound::WavWriter::new(&mut header, spec)
        .and_then(|writer| writer.finalize())
        .map_err(|error| AudioError::Internal(error.to_string()))?;
    Ok(header.into_inner())
}

/// Single-range `bytes=` parsing per RFC 9110 §14.1.2, returning an inclusive
/// `(start, end)` clamped to the body, or `None` when unsatisfiable.
pub(crate) fn parse_range(header: &str, total: usize) -> Option<(usize, usize)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let (start, end) = spec.split_once('-')?;
    if total == 0 {
        return None;
    }
    let last = total - 1;
    match (start.trim(), end.trim()) {
        ("", suffix) => {
            let length: usize = suffix.parse().ok()?;
            if length == 0 {
                return None;
            }
            Some((total - length.min(total), last))
        }
        (start, "") => {
            let start: usize = start.parse().ok()?;
            (start <= last).then_some((start, last))
        }
        (start, end) => {
            let start: usize = start.parse().ok()?;
            let end: usize = end.parse().ok()?;
            if start > end || start > last {
                return None;
            }
            Some((start, end.min(last)))
        }
    }
}

fn serve_bytes(audio: Audio, range: Option<&str>) -> Response {
    let total = audio.bytes.len();
    let mut extra_headers = vec![("Accept-Ranges".to_string(), "bytes".to_string())];
    if audio.missing_chunks > 0 {
        extra_headers.push((
            "X-Fung-Missing-Chunks".to_string(),
            audio.missing_chunks.to_string(),
        ));
    }
    match range.map(|header| parse_range(header, total)) {
        None => Response {
            status: "200 OK",
            content_type: audio.mime,
            body: audio.bytes,
            extra_headers,
        },
        Some(Some((start, end))) => {
            extra_headers.push((
                "Content-Range".to_string(),
                format!("bytes {start}-{end}/{total}"),
            ));
            Response {
                status: "206 Partial Content",
                content_type: audio.mime,
                body: audio.bytes[start..=end].to_vec(),
                extra_headers,
            }
        }
        Some(None) => {
            extra_headers.push(("Content-Range".to_string(), format!("bytes */{total}")));
            Response {
                status: "416 Range Not Satisfiable",
                content_type: "application/json",
                body: br#"{"error":"RANGE_NOT_SATISFIABLE"}"#.to_vec(),
                extra_headers,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use genesis_block_native::{OpenOptions, Storage};
    use sha2::{Digest, Sha256};
    use std::path::PathBuf;

    fn open_genesis() -> (PathBuf, Storage) {
        let path = std::env::temp_dir().join(format!("fung-local-api-test-{}", Uuid::new_v4()));
        let storage = open_genesis_at(&path);
        (path, storage)
    }

    fn open_genesis_at(path: &Path) -> Storage {
        let storage = Storage::open(OpenOptions {
            path: path.display().to_string(),
            page_cache_mb: Some(16),
            read_only: Some(false),
            vector_dim: Some(4),
            retention: None,
        })
        .expect("open GenesisBlockDB");
        genesis_adapter::install(&storage).expect("install schema");
        storage
    }

    /// Match the desktop's production Genesis open options in app_state().
    /// Most local API unit fixtures use a smaller vector dimension, but a
    /// database copied into the native app must retain the same collection
    /// definition as the real desktop startup.
    fn open_desktop_genesis_at(path: &Path) -> Storage {
        let storage = Storage::open(OpenOptions {
            path: path.display().to_string(),
            page_cache_mb: Some(64),
            read_only: Some(false),
            vector_dim: Some(384),
            retention: None,
        })
        .expect("open GenesisBlockDB with desktop options");
        genesis_adapter::install(&storage).expect("install schema");
        storage
    }

    struct AcceptanceListener {
        base_url: String,
        stop: Arc<AtomicBool>,
    }

    impl Drop for AcceptanceListener {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::SeqCst);
        }
    }

    fn spawn_acceptance_listener(
        storage: Arc<Storage>,
        dir: PathBuf,
        control: LocalApiControl,
        host: Option<Arc<ImportHost>>,
    ) -> AcceptanceListener {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind disposable loopback API");
        let bind = listener
            .local_addr()
            .expect("loopback API address")
            .to_string();
        let stop = Arc::new(AtomicBool::new(false));
        spawn_listener(
            listener,
            storage,
            dir,
            Arc::new(control),
            host,
            Arc::clone(&stop),
        )
        .expect("start disposable loopback API");
        AcceptanceListener {
            base_url: format!("http://{bind}"),
            stop,
        }
    }

    fn write_wav(path: &Path, sample_rate: u32, samples: &[i16]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for sample in samples {
            writer.write_sample(*sample).unwrap();
        }
        writer.finalize().unwrap();
    }

    fn chunk_row(
        id: &str,
        recording_id: &str,
        seq: i64,
        path: &Path,
    ) -> genesis_block_native::RelationalRowMutation {
        genesis_adapter::upsert(
            "audio_chunks",
            json!({
                "id": id,
                "recording_id": recording_id,
                "sequence_no": seq,
                "file_path": path.display().to_string(),
                "start_ms": 0,
                "end_ms": 1000,
                "byte_size": 0,
                "checksum": "",
                "created_at": "2026-09-13T00:00:00Z",
            }),
        )
    }

    /// One project with a two-channel live recording (two mic slices, one
    /// system slice) and a whole-file import.
    fn seed(storage: &Storage, project_dir: &Path) {
        let live = project_dir.join("live").join("rec-live").join("chunks");
        write_wav(&live.join("mic-00001.wav"), 16_000, &[1, 2, 3]);
        write_wav(&live.join("mic-00002.wav"), 16_000, &[4, 5]);
        write_wav(&live.join("system-00001.wav"), 16_000, &[9, 9, 9, 9]);
        let import = project_dir
            .join("imports")
            .join("rec-import")
            .join("meeting.m4a");
        fs::create_dir_all(import.parent().unwrap()).unwrap();
        fs::write(&import, b"not really aac").unwrap();

        genesis_adapter::commit_rows(
            storage,
            vec![
                genesis_adapter::upsert(
                    "projects",
                    json!({"id": "p1", "name": "Standup", "storage_path": project_dir.display().to_string(), "created_at": "t", "updated_at": "t"}),
                ),
                genesis_adapter::upsert(
                    "recordings",
                    json!({"id": "rec-live", "project_id": "p1", "source": "microphone", "input_path": null, "canonical_audio_path": "manifest", "status": "completed", "duration_ms": 5000, "created_at": "2026-09-13T10:00:00Z", "updated_at": "t"}),
                ),
                genesis_adapter::upsert(
                    "recordings",
                    json!({"id": "rec-import", "project_id": "p1", "source": "import", "input_path": "meeting.m4a", "canonical_audio_path": "manifest", "status": "completed", "duration_ms": 9000, "created_at": "2026-09-12T10:00:00Z", "updated_at": "t"}),
                ),
                chunk_row("c-mic-2", "rec-live", 3, &live.join("mic-00002.wav")),
                chunk_row("c-mic-1", "rec-live", 1, &live.join("mic-00001.wav")),
                chunk_row("c-sys-1", "rec-live", 2, &live.join("system-00001.wav")),
                chunk_row("c-import", "rec-import", 1, &import),
            ],
        )
        .expect("seed rows");
    }

    fn control() -> LocalApiControl {
        LocalApiControl {
            bind: "127.0.0.1:1".to_string(),
            token: "secret-token".to_string(),
            lan: None,
        }
    }

    fn get(path: &str, headers: &[(&str, &str)]) -> Request {
        let mut head = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        parse_request(&head).unwrap()
    }

    #[test]
    fn parses_request_line_query_and_headers() {
        let request = get(
            "/recordings/abc/audio?channel=mic&token=t%20k",
            &[("Authorization", "Bearer x"), ("RANGE", " bytes=0-1 ")],
        );
        assert_eq!(request.method, "GET");
        assert_eq!(request.path, "/recordings/abc/audio");
        assert_eq!(request.query["channel"], "mic");
        assert_eq!(request.query["token"], "t k");
        assert_eq!(request.headers["authorization"], "Bearer x");
        assert_eq!(request.headers["range"], "bytes=0-1");
        assert!(parse_request("").is_none());
    }

    #[test]
    fn range_parsing_follows_rfc_9110() {
        assert_eq!(parse_range("bytes=0-1", 10), Some((0, 1)));
        assert_eq!(parse_range("bytes=5-", 10), Some((5, 9)));
        assert_eq!(parse_range("bytes=-3", 10), Some((7, 9)));
        assert_eq!(
            parse_range("bytes=0-99", 10),
            Some((0, 9)),
            "end is clamped"
        );
        assert_eq!(parse_range("bytes=10-", 10), None, "start past the end");
        assert_eq!(parse_range("bytes=4-2", 10), None);
        assert_eq!(
            parse_range("bytes=0-1,4-5", 10),
            None,
            "multi-range unsupported"
        );
        assert_eq!(parse_range("items=0-1", 10), None);
        assert_eq!(parse_range("bytes=0-", 0), None);
    }

    #[test]
    fn origin_allowlist_is_production_web_plus_loopback_dev() {
        assert!(origin_allowed("https://fung-seven.vercel.app"));
        assert!(origin_allowed("http://localhost:5173"));
        assert!(origin_allowed("http://127.0.0.1:1420"));
        assert!(origin_allowed("http://localhost"));
        assert!(!origin_allowed("https://evil.example"));
        assert!(!origin_allowed("http://localhost.evil.example"));
        assert!(!origin_allowed("http://127.0.0.1.evil.example"));
        assert!(!origin_allowed("null"));
        assert!(
            !origin_allowed("fung-seven.vercel.app"),
            "scheme is part of the origin"
        );
    }

    #[test]
    fn token_is_accepted_from_header_or_query_only_when_exact() {
        let token = "secret-token";
        assert!(authorized(
            &get("/recordings", &[("Authorization", "Bearer secret-token")]),
            token
        ));
        assert!(authorized(
            &get("/recordings?token=secret-token", &[]),
            token
        ));
        assert!(!authorized(
            &get("/recordings", &[("Authorization", "Bearer secret-toke")]),
            token
        ));
        assert!(!authorized(
            &get("/recordings", &[("Authorization", "Bearer secret-token2")]),
            token
        ));
        assert!(!authorized(&get("/recordings?token=", &[]), token));
        assert!(!authorized(&get("/recordings", &[]), token));
        assert!(
            !authorized(
                &get("/recordings", &[("Authorization", "secret-token")]),
                token
            ),
            "scheme required"
        );
    }

    #[test]
    fn health_is_open_but_everything_else_needs_the_token() {
        let (dir, storage) = open_genesis();
        let control = control();
        let health = route(&get("/health", &[]), &storage, &dir, &control, None);
        assert_eq!(health.status, "200 OK");

        let denied = route(&get("/recordings", &[]), &storage, &dir, &control, None);
        assert_eq!(denied.status, "401 Unauthorized");

        let denied = route(
            &get("/recordings/x/audio?token=wrong", &[]),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(denied.status, "401 Unauthorized");

        let preflight = route(
            &parse_request(
                "OPTIONS /recordings HTTP/1.1\r\nOrigin: https://fung-seven.vercel.app\r\n",
            )
            .unwrap(),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(
            preflight.status, "204 No Content",
            "preflight carries no token and must not 401"
        );

        let post = route(
            &parse_request("POST /recordings HTTP/1.1\r\nAuthorization: Bearer secret-token\r\n")
                .unwrap(),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(
            post.status, "404 Not Found",
            "POST exists for /recordings/import only"
        );
        let put = route(
            &parse_request("PUT /recordings HTTP/1.1\r\nAuthorization: Bearer secret-token\r\n")
                .unwrap(),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(put.status, "405 Method Not Allowed");
    }

    #[test]
    fn lists_recordings_newest_first_with_channels_from_chunk_names() {
        let (dir, storage) = open_genesis();
        let project = dir.join("project");
        seed(&storage, &project);

        let value = list_recordings(&storage).unwrap();
        let list = value["recordings"].as_array().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0]["id"], "rec-live", "newest first");
        assert_eq!(list[0]["projectName"], "Standup");
        assert_eq!(list[0]["durationMs"], 5000);
        assert_eq!(list[0]["channels"], json!(["mic", "system"]));
        assert_eq!(list[0]["chunkCount"], 3);
        assert_eq!(list[1]["id"], "rec-import");
        assert_eq!(list[1]["channels"], json!(["file"]));
    }

    #[test]
    fn stitches_a_channel_in_slice_order_regardless_of_row_order() {
        let (dir, storage) = open_genesis();
        let project = dir.join("project");
        seed(&storage, &project);

        // mic-00002 was inserted with a higher sequence_no than system-00001
        // and before mic-00001; the filename ordinal is what orders slices.
        let audio = build_audio(&storage, "rec-live", Some("mic")).unwrap();
        assert_eq!(audio.mime, "audio/wav");
        assert_eq!(audio.missing_chunks, 0);
        let reader = hound::WavReader::new(Cursor::new(&audio.bytes)).unwrap();
        assert_eq!(reader.spec().sample_rate, 16_000);
        let samples: Vec<i16> = reader.into_samples::<i16>().map(Result::unwrap).collect();
        assert_eq!(samples, vec![1, 2, 3, 4, 5]);

        let system = build_audio(&storage, "rec-live", Some("system")).unwrap();
        let samples: Vec<i16> = hound::WavReader::new(Cursor::new(&system.bytes))
            .unwrap()
            .into_samples::<i16>()
            .map(Result::unwrap)
            .collect();
        assert_eq!(samples, vec![9, 9, 9, 9]);

        // No channel asked for: the first available (mic) is served.
        let default = build_audio(&storage, "rec-live", None).unwrap();
        assert_eq!(default.bytes, audio.bytes);
    }

    #[test]
    fn whole_file_imports_are_served_as_the_file_with_their_mime() {
        let (dir, storage) = open_genesis();
        let project = dir.join("project");
        seed(&storage, &project);

        let audio = build_audio(&storage, "rec-import", None).unwrap();
        assert_eq!(audio.mime, "audio/mp4");
        assert_eq!(audio.bytes, b"not really aac");
    }

    #[test]
    fn missing_recording_channel_or_chunks_are_not_found_not_panics() {
        let (dir, storage) = open_genesis();
        let project = dir.join("project");
        seed(&storage, &project);

        assert!(matches!(
            build_audio(&storage, "nope", None),
            Err(AudioError::NotFound(_))
        ));
        assert!(matches!(
            build_audio(&storage, "rec-import", Some("mic")),
            Err(AudioError::NotFound(_))
        ));

        // A ledger row whose path climbs out of the project is treated as
        // absent, never followed.
        genesis_adapter::commit_rows(
            &storage,
            vec![
                genesis_adapter::upsert(
                    "recordings",
                    json!({"id": "rec-evil", "project_id": "p1", "source": "microphone", "input_path": null, "canonical_audio_path": "m", "status": "completed", "duration_ms": 1, "created_at": "2026-09-13T11:00:00Z", "updated_at": "t"}),
                ),
                chunk_row("c-evil", "rec-evil", 1, Path::new("../../../live/x/chunks/mic-00001.wav")),
            ],
        )
        .unwrap();
        match build_audio(&storage, "rec-evil", Some("mic")) {
            Err(AudioError::NotFound(detail)) => assert!(detail.contains("none of the 1 chunks")),
            other => panic!("expected NotFound, got {other:?}"),
        }
    }

    #[test]
    fn missing_slices_are_skipped_and_counted() {
        let (dir, storage) = open_genesis();
        let project = dir.join("project");
        seed(&storage, &project);
        fs::remove_file(project.join("live/rec-live/chunks/mic-00001.wav")).unwrap();

        let audio = build_audio(&storage, "rec-live", Some("mic")).unwrap();
        assert_eq!(audio.missing_chunks, 1);
        let samples: Vec<i16> = hound::WavReader::new(Cursor::new(&audio.bytes))
            .unwrap()
            .into_samples::<i16>()
            .map(Result::unwrap)
            .collect();
        assert_eq!(samples, vec![4, 5]);

        let response = route(
            &get(
                "/recordings/rec-live/audio?channel=mic&token=secret-token",
                &[],
            ),
            &storage,
            &dir,
            &control(),
            None,
        );
        assert_eq!(response.status, "200 OK");
        assert!(response
            .extra_headers
            .contains(&("X-Fung-Missing-Chunks".to_string(), "1".to_string())));
    }

    #[test]
    fn audio_route_honours_range_requests() {
        let (dir, storage) = open_genesis();
        let project = dir.join("project");
        seed(&storage, &project);
        let control = control();

        let full = route(
            &get("/recordings/rec-import/audio?token=secret-token", &[]),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(full.status, "200 OK");
        assert_eq!(full.content_type, "audio/mp4");
        assert_eq!(full.body, b"not really aac");
        assert!(full
            .extra_headers
            .contains(&("Accept-Ranges".to_string(), "bytes".to_string())));

        let partial = route(
            &get(
                "/recordings/rec-import/audio?token=secret-token",
                &[("Range", "bytes=4-9")],
            ),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(partial.status, "206 Partial Content");
        assert_eq!(partial.body, b"really");
        assert!(partial
            .extra_headers
            .contains(&("Content-Range".to_string(), "bytes 4-9/14".to_string())));

        let bad = route(
            &get(
                "/recordings/rec-import/audio?token=secret-token",
                &[("Range", "bytes=50-")],
            ),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(bad.status, "416 Range Not Satisfiable");
        assert!(bad
            .extra_headers
            .contains(&("Content-Range".to_string(), "bytes */14".to_string())));
    }

    #[test]
    fn audio_route_rejects_nested_or_empty_ids() {
        let (dir, storage) = open_genesis();
        let control = control();
        for path in [
            "/recordings//audio",
            "/recordings/a/b/audio",
            "/recordings/a/audio/",
        ] {
            let response = route(
                &get(&format!("{path}?token=secret-token"), &[]),
                &storage,
                &dir,
                &control,
                None,
            );
            assert_eq!(response.status, "404 Not Found", "{path}");
        }
    }

    #[test]
    fn connect_url_carries_the_token_in_the_fragment() {
        let control = LocalApiControl {
            bind: "127.0.0.1:4321".to_string(),
            token: "abc".to_string(),
            lan: None,
        };
        assert_eq!(control.connect_url(), "http://127.0.0.1:4321/#abc");
    }

    /// Accepts exactly one connection and runs the production handler on it,
    /// so the framing a browser sees (head reading, `Content-Length`, CORS
    /// headers) is exercised over a real socket, not just the router.
    fn spawn_once(storage: Arc<Storage>, dir: PathBuf, control: LocalApiControl) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let bind = listener.local_addr().unwrap().to_string();
        thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_stream(stream, &storage, &dir, &control, None);
        });
        bind
    }

    fn raw_request(bind: &str, head: &str) -> String {
        let mut stream = TcpStream::connect(bind).unwrap();
        stream.write_all(head.as_bytes()).unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).unwrap();
        String::from_utf8_lossy(&response).into_owned()
    }

    #[test]
    fn serves_health_over_a_real_socket_with_an_exact_content_length() {
        let (dir, storage) = open_genesis();
        let bind = spawn_once(Arc::new(storage), dir, control());
        let response = raw_request(&bind, "GET /health HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        let (head, body) = response.split_once("\r\n\r\n").unwrap();
        let length: usize = head
            .lines()
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(body.len(), length);
        assert!(body.contains("\"app\":\"FUNG\""));
        assert!(
            !head.contains("Access-Control-Allow-Origin"),
            "no Origin on the request, no CORS grant on the response"
        );
    }

    #[test]
    fn meeting_task_integration_remains_loopback_only() {
        assert!(integration_loopback(Some(
            "127.0.0.1:4319".parse().unwrap()
        )));
        assert!(integration_loopback(Some("[::1]:4319".parse().unwrap())));
        assert!(!integration_loopback(Some(
            "192.168.1.20:4319".parse().unwrap()
        )));
        assert!(!integration_loopback(Some("0.0.0.0:4319".parse().unwrap())));
        assert!(!integration_loopback(None));
    }

    #[test]
    fn meeting_task_integration_snapshot_and_body_bound_over_socket() {
        let (dir, storage) = open_genesis();
        seed(&storage, &dir);
        let bind = spawn_once(Arc::new(storage), dir, control());
        let response=raw_request(&bind,"GET /integrations/meeting-task-manager/v1/recordings/rec-live/snapshot HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer secret-token\r\nOrigin: http://127.0.0.1:4319\r\n\r\n");
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert!(response.contains("Access-Control-Allow-Origin: http://127.0.0.1:4319\r\n"));
        let body: Value = serde_json::from_str(response.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(body["sourceMode"], "legacy");
        assert_eq!(body["coverage"]["speech"], "empty");

        let (dir, storage) = open_genesis();
        let bind = spawn_once(Arc::new(storage), dir, control());
        let response=raw_request(&bind,&format!("POST /integrations/meeting-task-manager/v1/action-drafts HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer secret-token\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",crate::meeting_task_manager::MAX_REQUEST_BYTES+1));
        assert!(
            response.starts_with("HTTP/1.1 413 Payload Too Large\r\n"),
            "{response}"
        );
    }

    /// Explicit QA-only harness. Production HTTP routing is exercised against a
    /// disposable ledger and an obviously synthetic Ollama-shaped fixture.
    /// No production runtime/provider/source is opened or modified.
    #[test]
    #[ignore = "manual browser fixture; 15-minute bounded lifetime"]
    fn meeting_task_browser_fixture() {
        let port: u16 = std::env::var("FUNG_MEETING_TASK_QA_PORT")
            .expect("set FUNG_MEETING_TASK_QA_PORT explicitly")
            .parse()
            .unwrap();
        let stop_file = std::path::PathBuf::from(
            std::env::var("FUNG_MEETING_TASK_QA_STOP_FILE")
                .expect("set FUNG_MEETING_TASK_QA_STOP_FILE explicitly"),
        );
        assert!(!stop_file.exists(), "fixture stop file already exists");
        let (dir, storage) = open_genesis();
        seed(&storage, &dir);
        let model_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}", model_listener.local_addr().unwrap());
        genesis_adapter::commit_rows(&storage,vec![
            genesis_adapter::upsert("model_providers",json!({"id":"ollama-summary-intent","label":"QA fixture — no real model",
                "runtime_location":"local","kind":"summary_intent","enabled":true,
                "config_json":{"endpoint":endpoint,"model":"qa-fixture:not-real"},"created_at":"t","updated_at":"t"})),
            genesis_adapter::upsert("transcript_segments",json!({"id":"qa-s1","project_id":"p1","recording_id":"rec-live",
                "speaker_id":null,"start_ms":0,"end_ms":1000,"text":"Chef รับหน้าที่เลือกแบบเว็บไซต์ MUJEEN ภายในวันศุกร์",
                "confidence":null,"created_at":"t","updated_at":"t"})),
        ]).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let model_stop = stop.clone();
        let active_model_socket = Arc::new(Mutex::new(None::<TcpStream>));
        let model_socket = active_model_socket.clone();
        model_listener.set_nonblocking(true).unwrap();
        let model_thread = thread::spawn(move || {
            while !model_stop.load(Ordering::SeqCst) {
                let (mut stream, _) = match model_listener.accept() {
                    Ok(value) => value,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(40));
                        continue;
                    }
                    Err(_) => break,
                };
                stream.set_nonblocking(false).unwrap();
                {
                    let mut active = model_socket.lock().unwrap();
                    if model_stop.load(Ordering::SeqCst) {
                        break;
                    }
                    *active = Some(stream.try_clone().unwrap());
                }
                let response = match read_request(&mut stream) {
                    Ok(request) if request.path == "/api/tags" => Response::json(
                        "200 OK",
                        json!({"models":[{"name":"qa-fixture:not-real","capabilities":["completion"]}]}),
                    ),
                    Ok(request) if request.path == "/api/chat" => {
                        let envelope: Value = serde_json::from_slice(&request.body).unwrap();
                        let input: Value = serde_json::from_str(
                            envelope["messages"][1]["content"].as_str().unwrap(),
                        )
                        .unwrap();
                        let segment = &input["segments"][0];
                        let quote = segment["text"]
                            .as_str()
                            .unwrap()
                            .chars()
                            .take(200)
                            .collect::<String>();
                        let output = json!({"items":[{"kind":"task","title":"QA fixture task — not real AI","deliverable":null,
                            "suggestedResponsibleLabel":null,"suggestedDueText":null,
                            "evidence":[{"segmentId":segment["segmentId"],"quote":quote}]}]});
                        Response::json(
                            "200 OK",
                            json!({"message":{"role":"assistant","content":output.to_string()}}),
                        )
                    }
                    _ => Response::json("404 Not Found", json!({"error":"QA_FIXTURE_ONLY"})),
                };
                write_response(&mut stream, response, None);
                *model_socket.lock().unwrap() = None;
            }
        });
        let bind = format!("127.0.0.1:{port}");
        let listener = TcpListener::bind(&bind).unwrap();
        let control = LocalApiControl {
            bind: bind.clone(),
            token: "meeting-task-qa-fixture-token".into(),
            lan: None,
        };
        let storage = Arc::new(storage);
        spawn_listener(
            listener,
            storage.clone(),
            dir.clone(),
            Arc::new(control),
            None,
            stop.clone(),
        )
        .unwrap();
        println!("QA_FIXTURE_READY http://{bind}/#meeting-task-qa-fixture-token model=qa-fixture:not-real modelEndpoint={endpoint} recording=rec-live upload=unavailable");
        let deadline = std::time::Instant::now() + Duration::from_secs(15 * 60);
        while std::time::Instant::now() < deadline && !stop_file.exists() {
            thread::sleep(Duration::from_millis(100));
        }
        stop.store(true, Ordering::SeqCst);
        if let Some(socket) = active_model_socket.lock().unwrap().as_ref() {
            let _ = socket.shutdown(std::net::Shutdown::Both);
        }
        model_thread.join().unwrap();
        println!("QA_FIXTURE_STOPPED");
        // Listener owns a storage Arc until its next poll; its temporary fixture
        // directory remains an identifiable test artifact, never user data.
    }

    #[test]
    fn cors_grant_follows_the_origin_allowlist_over_a_real_socket() {
        let (dir, storage) = open_genesis();
        let storage = Arc::new(storage);

        // A browser preflight from the production web origin: no token yet,
        // must be 204 with the grant and the private-network allowance.
        let bind = spawn_once(storage.clone(), dir.clone(), control());
        let response = raw_request(
            &bind,
            "OPTIONS /recordings HTTP/1.1\r\nHost: x\r\nOrigin: https://fung-seven.vercel.app\r\nAccess-Control-Request-Method: GET\r\nAccess-Control-Request-Headers: authorization\r\nAccess-Control-Request-Private-Network: true\r\n\r\n",
        );
        assert!(
            response.starts_with("HTTP/1.1 204 No Content\r\n"),
            "{response}"
        );
        assert!(response.contains("Access-Control-Allow-Origin: https://fung-seven.vercel.app\r\n"));
        assert!(response.contains(
            "Access-Control-Allow-Headers: Authorization, Range, Content-Type, X-Fung-Filename\r\n"
        ));
        assert!(response.contains("Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n"));
        assert!(response.contains("Access-Control-Allow-Private-Network: true\r\n"));
        assert!(response.contains("Content-Length: 0\r\n"));

        // A disallowed origin with a valid token: the server still answers
        // (the token is the authorisation), but grants no CORS read, which
        // is what keeps another page in the same browser from seeing it.
        let bind = spawn_once(storage, dir, control());
        let response = raw_request(
            &bind,
            "GET /recordings HTTP/1.1\r\nHost: x\r\nOrigin: https://evil.example\r\nAuthorization: Bearer secret-token\r\n\r\n",
        );
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");
        assert!(response.contains("\"recordings\":[]"));
        assert!(
            !response.contains("Access-Control-Allow-Origin"),
            "a disallowed origin must get no CORS grant: {response}"
        );
    }

    #[test]
    fn root_serves_the_phone_page_without_the_token_in_it() {
        let (dir, storage) = open_genesis();
        let control = control();
        for path in ["/", "/index.html"] {
            let response = route(&get(path, &[]), &storage, &dir, &control, None);
            assert_eq!(response.status, "200 OK", "{path}");
            assert!(response.content_type.starts_with("text/html"));
            let body = String::from_utf8(response.body).unwrap();
            assert!(
                body.contains("ไฟล์ที่อัดไว้"),
                "the page is the recordings player"
            );
            assert!(
                body.contains("/recordings"),
                "the page talks to this origin's API"
            );
            assert!(
                !body.contains("secret-token"),
                "the page must never embed the token"
            );
            // The only URL-looking text is the paste placeholder; no script,
            // style, image, or fetch target may point off this origin.
            for needle in [
                "src=\"http",
                "href=\"http",
                "fetch(\"http",
                "@import",
                "url(",
            ] {
                assert!(
                    !body.contains(needle),
                    "the page must fetch nothing off-origin: {needle}"
                );
            }
            assert!(
                body.contains("connect-src 'self'"),
                "the page pins itself to its own origin with a CSP"
            );
            assert!(response
                .extra_headers
                .contains(&("X-Content-Type-Options".to_string(), "nosniff".to_string())));
        }
    }

    #[test]
    fn lan_url_needs_a_lan_listener_and_carries_its_port() {
        let mut control = control();
        assert_eq!(control.lan_url(), None, "off by default");
        control.lan = Some(LanShare {
            bind: "0.0.0.0:45678".to_string(),
            stop: Arc::new(AtomicBool::new(false)),
        });
        match control.lan_url() {
            // Runners without a default route have no LAN address; the UI
            // handles `None` explicitly, so both outcomes are legitimate.
            None => assert!(crate::primary_lan_ipv4().is_none()),
            Some(url) => {
                assert!(url.starts_with("http://"), "{url}");
                assert!(url.ends_with(":45678/#secret-token"), "{url}");
                assert!(
                    !url.contains("0.0.0.0"),
                    "the wildcard bind is not an address to dial"
                );
            }
        }
    }

    #[test]
    fn a_stopped_listener_releases_its_port() {
        let (dir, storage) = open_genesis();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let bind = listener.local_addr().unwrap().to_string();
        let stop = Arc::new(AtomicBool::new(false));
        spawn_listener(
            listener,
            Arc::new(storage),
            dir,
            Arc::new(control()),
            None,
            stop.clone(),
        )
        .unwrap();

        let response = raw_request(&bind, "GET /health HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(response.starts_with("HTTP/1.1 200 OK\r\n"), "{response}");

        stop.store(true, Ordering::SeqCst);
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        loop {
            if TcpStream::connect(&bind).is_err() {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "listener still accepting 3s after stop"
            );
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn post(path: &str, headers: &[(&str, &str)], body: &[u8]) -> Request {
        let mut head = format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n");
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        let mut request = parse_request(&head).unwrap();
        request.body = body.to_vec();
        request
    }

    fn import_host(storage: Arc<Storage>, data_root: PathBuf) -> ImportHost {
        let recording_output = RecordingOutputManager::load(data_root.clone(), data_root.clone())
            .expect("test recording output manager");
        ImportHost {
            genesis: storage,
            recording_output: Arc::new(Mutex::new(recording_output)),
            runtime: WhisperRuntime {
                python: PathBuf::from("python-that-does-not-exist"),
                script: PathBuf::from("transcribe.py"),
                cuda_bin: PathBuf::from("cuda"),
            },
        }
    }

    #[test]
    fn upload_metadata_is_derived_defensively() {
        assert_eq!(upload_extension(Some("audio/webm;codecs=opus")), "webm");
        assert_eq!(upload_extension(Some("audio/mp4")), "m4a");
        assert_eq!(upload_extension(Some("AUDIO/WAV")), "wav");
        assert_eq!(upload_extension(None), "bin");
        assert_eq!(upload_extension(Some("text/html")), "bin");

        assert_eq!(
            upload_project_name(Some("fung-web-2026-09-16-1203.webm")),
            "fung-web-2026-09-16-1203"
        );
        assert_eq!(
            upload_project_name(Some("..\\..\\evil<script>.webm")),
            "evilscript"
        );
        assert!(upload_project_name(None).starts_with("Web recording "));
        assert!(upload_project_name(Some("   ")).starts_with("Web recording "));
    }

    #[test]
    fn upload_needs_the_token_the_right_path_and_a_runtime() {
        let (dir, storage) = open_genesis();
        let control = control();
        let denied = route(
            &post("/recordings/import", &[], b"abc"),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(denied.status, "401 Unauthorized");

        let elsewhere = route(
            &post(
                "/recordings",
                &[("Authorization", "Bearer secret-token")],
                b"abc",
            ),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(
            elsewhere.status, "404 Not Found",
            "only /recordings/import takes a POST"
        );

        let no_runtime = route(
            &post(
                "/recordings/import",
                &[("Authorization", "Bearer secret-token")],
                b"abc",
            ),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(no_runtime.status, "503 Service Unavailable");
    }

    /// The whole browser → desktop hand-off short of the Whisper worker
    /// itself: the bytes land under the data root, a project and a running
    /// job exist in the ledger, the `202` names the recording the worker
    /// will write, and `/jobs/{id}` can be polled for it. The worker is
    /// pointed at a python that does not exist, so the job settles as
    /// `failed` rather than hanging the test on a real transcription.
    #[test]
    fn upload_takes_custody_creates_a_job_and_is_pollable() {
        let (dir, storage) = open_genesis();
        let storage = Arc::new(storage);
        let data_root = dir.join("data");
        let host = import_host(storage.clone(), data_root.clone());
        let control = control();

        let accepted = route(
            &post(
                "/recordings/import",
                &[
                    ("Authorization", "Bearer secret-token"),
                    ("Content-Type", "audio/webm;codecs=opus"),
                    ("X-Fung-Filename", "fung-web-2026-09-16-1203.webm"),
                ],
                b"\x1aE\xdf\xa3 not really webm",
            ),
            &storage,
            &dir,
            &control,
            Some(&host),
        );
        assert_eq!(
            accepted.status,
            "202 Accepted",
            "{}",
            String::from_utf8_lossy(&accepted.body)
        );
        let body: Value = serde_json::from_slice(&accepted.body).unwrap();
        let job_id = body["jobId"].as_str().unwrap().to_string();
        let project_id = body["projectId"].as_str().unwrap().to_string();
        let recording_id = body["recordingId"].as_str().unwrap().to_string();
        assert_eq!(body["extension"], "webm");

        let stored = data_root
            .join("imports")
            .join("web")
            .join(format!("{recording_id}.webm"));
        assert!(
            stored.is_file(),
            "upload must be written under the data root"
        );
        assert_eq!(fs::read(&stored).unwrap(), b"\x1aE\xdf\xa3 not really webm");

        let projects = genesis_adapter::query(
            &storage,
            "projects",
            &["name"],
            vec![genesis_adapter::eq("projects", "id", json!(project_id))],
            1,
        )
        .unwrap();
        assert_eq!(
            str_col(&projects[0], "projects", "name").as_deref(),
            Some("fung-web-2026-09-16-1203")
        );

        // Poll until the worker (with no python) settles the job.
        let mut last = String::new();
        for _ in 0..100 {
            let polled = route(
                &get(&format!("/jobs/{job_id}?token=secret-token"), &[]),
                &storage,
                &dir,
                &control,
                Some(&host),
            );
            assert_eq!(polled.status, "200 OK");
            let job: Value = serde_json::from_slice(&polled.body).unwrap();
            last = job["job"]["status"].as_str().unwrap_or("").to_string();
            if last == "failed" || last == "completed" {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(
            last, "failed",
            "no python on this host, so the job must fail — not hang"
        );

        let missing = route(
            &get("/jobs/nope?token=secret-token", &[]),
            &storage,
            &dir,
            &control,
            Some(&host),
        );
        assert_eq!(missing.status, "404 Not Found");
    }

    #[test]
    fn transcript_route_resolves_the_project_and_404s_the_unknown() {
        let (dir, storage) = open_genesis();
        let project_dir = dir.join("project");
        seed(&storage, &project_dir);
        let control = control();

        let ok = route(
            &get("/recordings/rec-live/transcript?token=secret-token", &[]),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(ok.status, "200 OK", "{}", String::from_utf8_lossy(&ok.body));
        let body: Value = serde_json::from_slice(&ok.body).unwrap();
        assert_eq!(body["projectId"], "p1");
        assert_eq!(body["recordingId"], "rec-live");
        assert!(body["transcript"]["segments"]
            .as_array()
            .unwrap()
            .is_empty());

        let missing = route(
            &get("/recordings/nope/transcript?token=secret-token", &[]),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(missing.status, "404 Not Found");
    }

    /// Body framing over a real socket: the head and the first body bytes
    /// arrive in one read, the rest in later ones, and `Content-Length`
    /// decides where the body ends. Without a runtime the route answers
    /// `503`, which is enough to prove the body was read and parsed.
    #[test]
    fn upload_body_is_read_to_content_length_over_a_real_socket() {
        let (dir, storage) = open_genesis();
        let bind = spawn_once(Arc::new(storage), dir, control());
        let body = vec![b'x'; 10_000];
        let mut stream = TcpStream::connect(&bind).unwrap();
        let head = format!(
            "POST /recordings/import HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer secret-token\r\nContent-Type: audio/webm\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(&body[..100]).unwrap();
        thread::sleep(Duration::from_millis(50));
        stream.write_all(&body[100..]).unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).unwrap();
        let response = String::from_utf8_lossy(&response);
        assert!(
            response.starts_with("HTTP/1.1 503 Service Unavailable\r\n"),
            "{response}"
        );

        let (dir, storage) = open_genesis();
        let bind = spawn_once(Arc::new(storage), dir, control());
        let oversized = raw_request(
            &bind,
            &format!(
                "POST /recordings/import HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer secret-token\r\nContent-Length: {}\r\n\r\n",
                MAX_UPLOAD_BYTES + 1
            ),
        );
        assert!(
            oversized.starts_with("HTTP/1.1 413 Payload Too Large\r\n"),
            "{oversized}"
        );
    }

    /// The real thing, end to end below the browser: a staged portable runtime
    /// transcribes a WAV uploaded over the production loopback listener, then
    /// production edit/export paths survive reopening the same pinned
    /// GenesisBlockDB store. Uses a disposable root because it writes recording
    /// files, exports and a database. Functional output is the gate; the
    /// English keyword score is diagnostic only so recognition quality can be
    /// tuned independently. This stays opt-in because it runs a real model.
    #[test]
    #[ignore]
    fn upload_transcribes_with_the_real_runtime() {
        let overall_started = std::time::Instant::now();
        let fixture = PathBuf::from(
            std::env::var("FUNG_UPLOAD_FIXTURE")
                .expect("FUNG_UPLOAD_FIXTURE=<path to a speech wav>"),
        );
        let expected_fixture_sha256 = std::env::var("FUNG_UPLOAD_FIXTURE_SHA256")
            .expect("FUNG_UPLOAD_FIXTURE_SHA256=<expected SHA-256>");
        assert_eq!(
            expected_fixture_sha256.len(),
            64,
            "expected a SHA-256 hex digest"
        );
        assert!(
            expected_fixture_sha256
                .chars()
                .all(|character| character.is_ascii_hexdigit()),
            "expected fixture SHA-256 must be hexadecimal"
        );
        let expected_key_words = std::env::var("FUNG_UPLOAD_EXPECTED_KEYWORDS")
            .expect("FUNG_UPLOAD_EXPECTED_KEYWORDS=<comma-separated expected speech words>")
            .split(',')
            .map(|word| word.trim().to_ascii_lowercase())
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>();
        assert!(
            expected_key_words.len() >= 5,
            "provide at least five expected speech keywords"
        );
        assert!(
            expected_key_words.iter().all(|word| word.is_ascii()),
            "this acceptance keyword matcher is scoped to English/ASCII fixtures"
        );
        let acceptance_root = PathBuf::from(
            std::env::var("FUNG_ACCEPTANCE_ROOT")
                .expect("FUNG_ACCEPTANCE_ROOT=<new disposable acceptance directory>"),
        );
        assert!(
            !acceptance_root.exists(),
            "refusing to reuse acceptance output: {}",
            acceptance_root.display()
        );

        assert_eq!(
            std::env::var("FUNG_TRANSCRIPTION_PROFILE").unwrap_or_default(),
            "cpu",
            "acceptance must explicitly use CPU transcription"
        );
        assert_eq!(
            std::env::var("FUNG_TRANSCRIPTION_COMPUTE_TYPE").unwrap_or_default(),
            "int8",
            "acceptance must explicitly use CPU int8"
        );
        assert_eq!(
            std::env::var("FUNG_WHISPER_MODEL_PROFILE").unwrap_or_default(),
            "turbo",
            "acceptance must use the operational large-v3-turbo model"
        );

        let root = crate::source_root();
        let runtime = WhisperRuntime {
            python: root
                .join(".venv-whisper")
                .join("Scripts")
                .join("python.exe"),
            script: root.join("scripts").join("transcribe.py"),
            cuda_bin: root.join("runtime").join("cuda12").join("bin"),
        };
        assert!(
            runtime.python.is_file(),
            "stage the whisper runtime first: {}",
            runtime.python.display()
        );
        let runtime_root = runtime
            .python
            .parent()
            .and_then(Path::parent)
            .expect("portable runtime root");
        let manifest: Value = serde_json::from_slice(
            &fs::read(runtime_root.join("manifest.json")).expect("read runtime manifest"),
        )
        .expect("parse runtime manifest");
        assert!(
            manifest["models"].as_array().is_some_and(|models| {
                models.iter().any(|model| {
                    model["name"] == "large-v3-turbo"
                        && model["revision"] == "0a363e9161cbc7ed1431c9597a8ceaf0c4f78fcf"
                })
            }),
            "runtime manifest does not contain the pinned turbo model revision"
        );

        fs::create_dir_all(&acceptance_root).expect("create disposable acceptance directory");
        let dir = acceptance_root.join("genesisdb");
        assert!(
            !dir.exists(),
            "refusing to reuse Genesis store: {}",
            dir.display()
        );
        // Production app_state() opens with page_cache_mb=64 and vector_dim=384.
        // Keep this accepted database compatible with a copied-profile native boot.
        let database_open_started = std::time::Instant::now();
        let storage = Arc::new(open_desktop_genesis_at(&dir));
        let database_open_ms = database_open_started.elapsed().as_secs_f64() * 1000.0;
        eprintln!("acceptance_genesis_options=page_cache_mb:64,vector_dim:384");
        let data_root = acceptance_root.join("recordings");
        let recording_output = RecordingOutputManager::load(data_root.clone(), data_root.clone())
            .expect("test recording output manager");
        let host = Arc::new(ImportHost {
            genesis: storage.clone(),
            recording_output: Arc::new(Mutex::new(recording_output)),
            runtime,
        });
        let first_control = control();
        let listener = spawn_acceptance_listener(
            Arc::clone(&storage),
            dir.clone(),
            first_control.clone(),
            Some(Arc::clone(&host)),
        );
        let base_url = listener.base_url.clone();
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(10))
            .build()
            .expect("build loopback HTTP client");
        let bytes = fs::read(&fixture).expect("read fixture");
        let actual_fixture_sha256 = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect::<String>();
        assert_eq!(
            actual_fixture_sha256,
            expected_fixture_sha256.to_ascii_uppercase(),
            "fixture digest mismatch"
        );
        let content_type = if fixture
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case("wav"))
        {
            "audio/wav"
        } else {
            "audio/webm"
        };

        let upload_started = std::time::Instant::now();
        let accepted = client
            .post(format!("{base_url}/recordings/import"))
            .bearer_auth(&first_control.token)
            .header("Content-Type", content_type)
            .header("X-Fung-Filename", "real-runtime-check.wav")
            .body(bytes.clone())
            .send()
            .expect("upload fixture through loopback HTTP");
        let accepted_status = accepted.status();
        let accepted_body = accepted.text().expect("read upload receipt");
        let upload_ms = upload_started.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(
            accepted_status,
            reqwest::StatusCode::ACCEPTED,
            "{accepted_body}"
        );
        let receipt: Value = serde_json::from_str(&accepted_body).unwrap();
        let job_id = receipt["jobId"].as_str().unwrap().to_string();
        let recording_id = receipt["recordingId"].as_str().unwrap().to_string();
        let project_id = receipt["projectId"].as_str().unwrap().to_string();

        let started = std::time::Instant::now();
        let mut status = String::new();
        let mut job = Value::Null;
        while started.elapsed() < Duration::from_secs(300) {
            let polled = client
                .get(format!(
                    "{base_url}/jobs/{job_id}?token={}",
                    first_control.token
                ))
                .send()
                .expect("poll import job through loopback HTTP");
            assert!(polled.status().is_success(), "job poll failed: {polled:?}");
            job = polled.json().expect("parse import job response");
            status = job["job"]["status"].as_str().unwrap_or("").to_string();
            if status == "completed" || status == "failed" {
                break;
            }
            thread::sleep(Duration::from_millis(500));
        }
        assert_eq!(status, "completed", "job did not complete: {job}");
        let transcription_ms = started.elapsed().as_secs_f64() * 1000.0;

        let transcript_read_started = std::time::Instant::now();
        let transcript = client
            .get(format!(
                "{base_url}/recordings/{recording_id}/transcript?token={}",
                first_control.token
            ))
            .send()
            .expect("read transcript through loopback HTTP");
        assert_eq!(transcript.status(), reqwest::StatusCode::OK);
        let body: Value = transcript.json().expect("parse transcript response");
        let segments = body["transcript"]["segments"].as_array().unwrap();
        assert!(
            !segments.is_empty(),
            "the fixture has speech; expected at least one segment"
        );
        let transcript_read_ms = transcript_read_started.elapsed().as_secs_f64() * 1000.0;
        let text: Vec<String> = segments
            .iter()
            .filter_map(|segment| segment["text"].as_str().map(str::to_string))
            .collect();
        let recognized_words = text
            .join(" ")
            .to_ascii_lowercase()
            .split(|character: char| !character.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_string)
            .collect::<std::collections::HashSet<_>>();
        let matched_key_words = expected_key_words
            .iter()
            .filter(|word| recognized_words.contains(word.as_str()))
            .count();
        eprintln!(
            "functional workflow produced {} transcript segments in {:.1}s; keyword score diagnostic only: {matched_key_words}/{}",
            segments.len(),
            transcription_ms / 1000.0,
            expected_key_words.len()
        );

        // Playback goes through the same authenticated local API route used
        // by the dashboard and must return the custodied upload bytes.
        let playback_started = std::time::Instant::now();
        let playback = client
            .get(format!(
                "{base_url}/recordings/{recording_id}/audio?channel=file&token={}",
                first_control.token
            ))
            .send()
            .expect("play imported audio through loopback HTTP");
        assert_eq!(playback.status(), reqwest::StatusCode::OK);
        assert_eq!(
            playback
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok()),
            Some("audio/wav")
        );
        let playback_bytes = playback.bytes().expect("read playback body");
        assert_eq!(
            playback_bytes.as_ref(),
            bytes.as_slice(),
            "playback must serve the imported fixture"
        );
        let playback_ms = playback_started.elapsed().as_secs_f64() * 1000.0;

        // Manual edits and exports use the production storage functions that
        // the desktop commands and export job call. They share the API's
        // Genesis store and the same recording/project IDs.
        let first_segment = segments.first().expect("at least one transcript segment");
        let segment_id = first_segment["id"]
            .as_str()
            .expect("transcript segment id")
            .to_string();
        let original_segment_text = first_segment["text"]
            .as_str()
            .expect("transcript segment text")
            .to_string();
        let corrected_text = format!("{original_segment_text} [acceptance edit]");
        let transcript_edit_started = std::time::Instant::now();
        crate::correct_transcript_segment_in_storage(
            &storage,
            &project_id,
            &recording_id,
            &segment_id,
            &corrected_text,
        )
        .expect("correct transcript through the production storage command");
        let transcript_edit_ms = transcript_edit_started.elapsed().as_secs_f64() * 1000.0;

        let subtitle_export_started = std::time::Instant::now();
        let subtitles =
            crate::transcript_export::render_subtitles(&storage, &project_id, &recording_id)
                .expect("render SRT and VTT through production export code");
        assert!(subtitles.cue_count > 0);
        assert!(fs::read_to_string(&subtitles.srt_path)
            .unwrap()
            .contains(&corrected_text));
        assert!(fs::read_to_string(&subtitles.vtt_path)
            .unwrap()
            .contains(&corrected_text));
        let subtitle_export_ms = subtitle_export_started.elapsed().as_secs_f64() * 1000.0;
        let audio_export_started = std::time::Instant::now();
        let audio_export = crate::audio_export::render_source_audio(
            &storage,
            &host.runtime,
            &project_id,
            &recording_id,
        )
        .expect("render source WAV through production export code")
        .expect("imported WAV should produce an audio export");
        assert_eq!(audio_export.kind, "wav");
        let audio_export_bytes = fs::read(&audio_export.file_path).unwrap();
        assert_eq!(audio_export_bytes, bytes);
        let audio_export_ms = audio_export_started.elapsed().as_secs_f64() * 1000.0;

        // The import is now a first-class desktop recording too.
        let listed: Value = client
            .get(format!(
                "{base_url}/recordings?token={}",
                first_control.token
            ))
            .send()
            .expect("list recordings through loopback HTTP")
            .json()
            .expect("parse recordings response");
        assert!(listed["recordings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|recording| recording["id"] == recording_id));

        // Simulate a desktop restart: close all handles, reopen the same
        // disposable Genesis path with the repository's pinned engine, and
        // prove job, edited transcript, and export inventory still read back.
        let recovery_started = std::time::Instant::now();
        let worker_drain_started = std::time::Instant::now();
        while Arc::strong_count(&storage) > 3
            && worker_drain_started.elapsed() < Duration::from_secs(5)
        {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            Arc::strong_count(&storage),
            3,
            "import worker must release its Genesis handle before restart"
        );
        listener.stop.store(true, Ordering::SeqCst);
        let listener_drain_started = std::time::Instant::now();
        while Arc::strong_count(&storage) > 2
            && listener_drain_started.elapsed() < Duration::from_secs(5)
        {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            Arc::strong_count(&storage),
            2,
            "loopback listener and request handlers must release Genesis before restart"
        );
        drop(host);
        drop(storage);
        let storage = Arc::new(open_desktop_genesis_at(&dir));
        let reopened_control = LocalApiControl {
            token: "post-restart-token".to_string(),
            ..control()
        };
        let reopened_listener = spawn_acceptance_listener(
            Arc::clone(&storage),
            dir.clone(),
            reopened_control.clone(),
            None,
        );
        let reopened_url = reopened_listener.base_url.clone();
        let reopened_job: Value = client
            .get(format!(
                "{reopened_url}/jobs/{job_id}?token={}",
                reopened_control.token
            ))
            .send()
            .expect("read job after reopening local service")
            .json()
            .expect("parse reopened job response");
        assert_eq!(reopened_job["job"]["status"], "completed");

        // The next check uses the desktop application, whose startup adopts
        // any persisted pending work. Keep this acceptance profile safe to
        // boot while Ollama is reserved elsewhere: every durable job must be
        // terminal, and this import-only flow must not have queued summary or
        // intent work as a side effect.
        let reopened_jobs =
            genesis_adapter::query_all(&storage, "jobs", &["id", "type", "status"], vec![])
                .expect("inspect all persisted jobs before native restart acceptance");
        assert!(
            !reopened_jobs.is_empty(),
            "expected the imported transcription job in the disposable ledger"
        );
        for row in &reopened_jobs {
            let job_type = row["jobs.type"].as_str().unwrap_or("");
            let job_status = row["jobs.status"].as_str().unwrap_or("");
            assert_eq!(
                job_status, "completed",
                "native startup must not inherit pending or failed work: {row}"
            );
            assert!(
                !matches!(
                    job_type,
                    "summary.generate" | "intent.infer" | "summary.intent"
                ),
                "native startup fixture must not contain summary/intent work: {row}"
            );
        }

        let reopened_transcript: Value = client
            .get(format!(
                "{reopened_url}/recordings/{recording_id}/transcript?token={}",
                reopened_control.token
            ))
            .send()
            .expect("read transcript after reopening local service")
            .json()
            .expect("parse reopened transcript response");
        let reopened_segments = reopened_transcript["transcript"]["segments"]
            .as_array()
            .expect("reopened transcript segments");
        assert!(reopened_segments.iter().any(|segment| {
            segment["id"].as_str() == Some(segment_id.as_str())
                && segment["text"].as_str() == Some(corrected_text.as_str())
        }));

        let reopened_recordings: Value = client
            .get(format!(
                "{reopened_url}/recordings?token={}",
                reopened_control.token
            ))
            .send()
            .expect("list recordings after reopening local service")
            .json()
            .expect("parse reopened recordings response");
        assert!(reopened_recordings["recordings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|recording| recording["id"] == recording_id));

        let reopened_exports = genesis_adapter::query_all(
            &storage,
            "export_artifacts",
            &["kind", "file_path"],
            vec![genesis_adapter::eq(
                "export_artifacts",
                "project_id",
                json!(project_id),
            )],
        )
        .expect("reopen export inventory");
        let export_kinds = reopened_exports
            .iter()
            .filter_map(|row| row["export_artifacts.kind"].as_str().map(str::to_string))
            .collect::<Vec<_>>();
        assert!(export_kinds.iter().any(|kind| kind == "srt"));
        assert!(export_kinds.iter().any(|kind| kind == "vtt"));
        assert!(export_kinds.iter().any(|kind| kind == "wav"));
        for row in reopened_exports {
            let path = row["export_artifacts.file_path"]
                .as_str()
                .expect("export artifact path");
            assert!(
                Path::new(path).is_file(),
                "missing export after reopen: {path}"
            );
        }

        let workflow_report = json!({
            "schemaVersion": "1.0",
            "status": "PASS",
            "workflow": "loopback_import_transcribe_edit_export_reopen",
            "qualityGate": "diagnostic_only",
            "transcriptionProfile": "cpu",
            "computeType": "int8",
            "whisperModelProfile": "large-v3-turbo",
            "whisperModelRevision": "0a363e9161cbc7ed1431c9597a8ceaf0c4f78fcf",
            "fixture": {
                "sha256": actual_fixture_sha256.clone(),
                "bytes": bytes.len()
            },
            "ids": {
                "projectId": project_id.clone(),
                "recordingId": recording_id.clone(),
                "jobId": job_id.clone()
            },
            "transcript": {
                "status": "PASS",
                "segmentCount": segments.len(),
                "keywordMatch": matched_key_words,
                "keywordCount": expected_key_words.len(),
                "keywordScorePercent": if expected_key_words.is_empty() { 0.0 } else {
                    (matched_key_words as f64 / expected_key_words.len() as f64) * 100.0
                }
            },
            "playback": {
                "status": "PASS",
                "byteCount": playback_bytes.len(),
                "matchesImportedAudio": true
            },
            "transcriptEdit": { "status": "PASS" },
            "exports": {
                "status": "PASS",
                "kinds": ["srt", "vtt", "wav"],
                "subtitleContainsEdit": true,
                "audioMatchesImportedAudio": true
            },
            "databaseReopen": {
                "status": "PASS",
                "jobCompleted": true,
                "editedTranscriptRetained": true,
                "recordingRetained": true,
                "exportsRetained": true
            },
            "timingsMs": {
                "initialDatabaseOpen": database_open_ms,
                "loopbackUpload": upload_ms,
                "transcriptionJob": transcription_ms,
                "transcriptRead": transcript_read_ms,
                "playbackRead": playback_ms,
                "transcriptEdit": transcript_edit_ms,
                "subtitleExport": subtitle_export_ms,
                "audioExport": audio_export_ms,
                "databaseCloseReopenAndReadback": recovery_started.elapsed().as_secs_f64() * 1000.0,
                "total": overall_started.elapsed().as_secs_f64() * 1000.0
            },
            "evidenceRoot": acceptance_root.display().to_string()
        });
        let report_path = acceptance_root.join("workflow-result.json");
        fs::write(
            &report_path,
            serde_json::to_vec_pretty(&workflow_report).expect("serialize workflow report"),
        )
        .expect("write structured workflow report");

        eprintln!(
            "restart readback passed; Genesis={}, project={}, recording={}, job={}, exports={:?}, report={}",
            dir.display(),
            project_id,
            recording_id,
            job_id,
            export_kinds,
            report_path.display()
        );
        reopened_listener.stop.store(true, Ordering::SeqCst);
        let server_drain_started = std::time::Instant::now();
        while Arc::strong_count(&storage) > 1
            && server_drain_started.elapsed() < Duration::from_secs(5)
        {
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(Arc::strong_count(&storage), 1);
        drop(storage);
    }

    // -----------------------------------------------------------------------
    // Contract read routes + fung-cli read commands
    // -----------------------------------------------------------------------

    const CLI_TOKEN: &str = "clitoken0123456789abcdef";

    fn cli_control() -> LocalApiControl {
        LocalApiControl {
            bind: "127.0.0.1:1".to_string(),
            token: CLI_TOKEN.to_string(),
            lan: None,
        }
    }

    /// `seed` plus speakers, transcript segments on both recordings, two
    /// jobs and a summary, so every read route has rows to return.
    fn seed_reads(storage: &Storage, project_dir: &Path) {
        seed(storage, project_dir);
        genesis_adapter::commit_rows(
            storage,
            vec![
                genesis_adapter::upsert(
                    "projects",
                    json!({"id": "p2", "name": "Empty", "storage_path": "s2", "active_recording_id": null, "created_at": "a", "updated_at": "a"}),
                ),
                genesis_adapter::upsert(
                    "speakers",
                    json!({"id": "spk-ann", "project_id": "p1", "key": "ann", "display_name": "Ann", "confidence": 0.8, "created_at": "t", "updated_at": "t"}),
                ),
                genesis_adapter::upsert(
                    "transcript_segments",
                    json!({"id": "seg-live", "project_id": "p1", "recording_id": "rec-live", "speaker_id": "spk-ann", "start_ms": 1000, "end_ms": 2000, "text": "live words", "confidence": 0.9, "created_at": "t", "updated_at": "t"}),
                ),
                genesis_adapter::upsert(
                    "transcript_segments",
                    json!({"id": "seg-import", "project_id": "p1", "recording_id": "rec-import", "speaker_id": null, "start_ms": 61_000, "end_ms": 62_000, "text": "imported words", "confidence": null, "created_at": "t", "updated_at": "t"}),
                ),
                genesis_adapter::upsert(
                    "jobs",
                    json!({"id": "job-old", "project_id": "p1", "type": "transcript.transcribe", "status": "completed", "progress": 100, "input_refs_json": ["rec-import"], "output_refs_json": [], "provider_id": null, "error_code": null, "error_message": null, "attempt_no": 1, "started_at": null, "finished_at": null, "created_at": "2026-09-12T10:00:00Z", "updated_at": "t"}),
                ),
                genesis_adapter::upsert(
                    "jobs",
                    json!({"id": "job-new", "project_id": "p1", "type": "summary.generate", "status": "failed", "progress": 40, "input_refs_json": [], "output_refs_json": [], "provider_id": null, "error_code": "E", "error_message": "ollama down", "attempt_no": 1, "started_at": null, "finished_at": null, "created_at": "2026-09-13T10:00:00Z", "updated_at": "t"}),
                ),
                genesis_adapter::upsert(
                    "model_providers",
                    json!({"id": "prov", "label": "Ollama", "runtime_location": "local", "kind": "summary_intent", "enabled": true, "config_json": {}, "created_at": "t", "updated_at": "t"}),
                ),
                genesis_adapter::upsert(
                    "model_runs",
                    json!({"id": "run-1", "recording_id": "rec-live", "provider_id": "prov", "model_name": "m", "task_kind": "summary.generate:whole_story", "runtime_location": "local", "input_ref": "rec-live", "output_ref": "o", "parameters_json": {}, "created_at": "t"}),
                ),
                genesis_adapter::upsert(
                    "summaries",
                    json!({"id": "sum-1", "project_id": "p1", "kind": "whole_story", "content": "Budget talk", "evidence_refs_json": ["seg-live"], "model_run_id": "run-1", "created_at": "t", "updated_at": "t"}),
                ),
            ],
        )
        .expect("seed read rows");
    }

    fn run_cli(line: &str, connect_url: Option<&str>) -> (i32, String, String) {
        let args: Vec<String> = line.split_whitespace().map(str::to_string).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = crate::cli_client::run(&args, connect_url, &mut out, &mut err);
        let (out, err) = (
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        );
        assert!(
            !out.contains(CLI_TOKEN) && !err.contains(CLI_TOKEN),
            "the token must never be printed"
        );
        (code, out, err)
    }

    #[test]
    fn contract_read_routes_need_the_token_and_return_contract_fields() {
        let (dir, storage) = open_genesis();
        seed_reads(&storage, &dir);
        let control = control();
        let bearer = [("Authorization", "Bearer secret-token")];
        for path in ["/projects", "/jobs", "/transcripts/p1", "/summaries/p1"] {
            assert!(is_contract_read_path(path), "{path}");
            let denied = route(&get(path, &[]), &storage, &dir, &control, None);
            assert_eq!(denied.status, "401 Unauthorized", "{path}");
        }
        assert!(!is_contract_read_path("/jobs/job-new"));
        assert!(!is_contract_read_path("/recordings"));
        // A token in the URL is not accepted on these routes.
        let query_token = route(
            &get("/projects?token=secret-token", &[]),
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(query_token.status, "401 Unauthorized");

        let body = |path: &str| -> Value {
            let response = route(&get(path, &bearer), &storage, &dir, &control, None);
            assert_eq!(response.status, "200 OK", "{path}");
            serde_json::from_slice(&response.body).unwrap()
        };

        let projects = body("/projects");
        let first = &projects["items"][0];
        assert_eq!(first["id"], "p1", "most recently updated first");
        let mut keys: Vec<&str> = first
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "active_recording_id",
                "created_at",
                "id",
                "name",
                "storage_path",
                "updated_at"
            ]
        );

        let jobs = body("/jobs");
        assert_eq!(jobs["items"][0]["id"], "job-new", "newest first");
        assert_eq!(jobs["items"][0]["type"], "summary.generate");
        assert!(jobs["items"][0].get("created_at").is_none());
        let failed = body("/jobs?status=failed&project_id=p1");
        assert_eq!(failed["items"].as_array().unwrap().len(), 1);
        let typed = body("/jobs?type=transcript.transcribe");
        assert_eq!(typed["items"][0]["id"], "job-old");
        assert_eq!(body("/jobs?project_id=p2")["items"], json!([]));

        let transcript = body("/transcripts/p1");
        assert_eq!(transcript["speakers"][0]["display_name"], "Ann");
        let ids: Vec<&str> = transcript["segments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|segment| segment["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids, ["seg-import", "seg-live"], "oldest recording first");

        let summaries = body("/summaries/p1");
        assert_eq!(summaries["items"][0]["evidence_refs"], json!(["seg-live"]));
        assert_eq!(summaries["items"][0]["model_run_id"], "run-1");
        assert_eq!(body("/summaries/p2")["items"], json!([]));

        for path in [
            "/transcripts/missing",
            "/summaries/missing",
            "/transcripts/",
            "/summaries/a/b",
        ] {
            let response = route(&get(path, &bearer), &storage, &dir, &control, None);
            assert_eq!(response.status, "404 Not Found", "{path}");
        }
    }

    #[test]
    fn job_list_redacts_source_refs_validates_filters_and_is_bounded() {
        let (dir, storage) = open_genesis();
        seed(&storage, &dir);
        let uuid = "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b";
        let job = |id: &str, created_at: &str, refs: Value| {
            genesis_adapter::upsert(
                "jobs",
                json!({"id": id, "project_id": "p1", "type": "transcript.transcribe", "status": "completed", "progress": 100, "input_refs_json": refs, "output_refs_json": [], "provider_id": null, "error_code": null, "error_message": null, "attempt_no": 1, "started_at": null, "finished_at": null, "created_at": created_at, "updated_at": "t"}),
            )
        };
        let mut rows = vec![job(
            "job-refs",
            "2027-01-01T00:00:00Z",
            json!([
                r"C:\Users\me\Meetings\board.m4a",
                "/home/me/board.wav",
                "https://bucket.example/a.m4a?X-Amz-Signature=secret",
                uuid,
                "transcription-mode:detailed",
                "enrollment:subject-1"
            ]),
        )];
        for index in 0..(JOB_LIST_LIMIT + 5) {
            rows.push(job(
                &format!("job-bulk-{index:04}"),
                &format!("2026-01-01T00:00:00.{index:04}Z"),
                json!([]),
            ));
        }
        genesis_adapter::commit_rows(&storage, rows).expect("seed jobs");
        let control = control();
        let bearer = [("Authorization", "Bearer secret-token")];
        let call = |path: &str| route(&get(path, &bearer), &storage, &dir, &control, None);

        let response = call("/jobs");
        assert_eq!(response.status, "200 OK");
        let body: Value = serde_json::from_slice(&response.body).unwrap();
        let items = body["items"].as_array().unwrap();
        assert_eq!(items.len(), JOB_LIST_LIMIT, "bounded to the newest jobs");
        assert_eq!(items[0]["id"], "job-refs", "newest first");
        assert_eq!(
            items[0]["input_refs"],
            json!([
                REDACTED_SOURCE,
                REDACTED_SOURCE,
                REDACTED_SOURCE,
                uuid,
                "transcription-mode:detailed"
            ])
        );
        let text = String::from_utf8_lossy(&response.body);
        assert!(!text.contains("Signature") && !text.contains("board"));

        // `/jobs/{id}` is unchanged: a caller holding the id still sees refs.
        let single = call("/jobs/job-refs");
        assert!(String::from_utf8_lossy(&single.body).contains("board.m4a"));

        for path in [
            "/jobs?status=exploded",
            "/jobs?type=rm.rf",
            "/jobs?status=FAILED",
        ] {
            let response = call(path);
            assert_eq!(response.status, "400 Bad Request", "{path}");
            assert!(String::from_utf8_lossy(&response.body).contains("INVALID_FILTER"));
        }
        assert_eq!(
            call("/jobs?status=completed&type=graph.build").status,
            "200 OK"
        );
    }

    #[test]
    fn contract_reads_are_refused_on_the_lan_listener() {
        let (dir, storage) = open_genesis();
        seed(&storage, &dir);
        let control = control();
        let bearer = [("Authorization", "Bearer secret-token")];
        let lan = Some("192.168.1.20:4319".parse().unwrap());
        let loopback = Some("127.0.0.1:4319".parse().unwrap());
        for path in ["/projects", "/jobs", "/transcripts/p1", "/summaries/p1"] {
            let request = get(path, &bearer);
            let refused = respond(&request, lan, &storage, &dir, &control, None);
            assert_eq!(refused.status, "403 Forbidden", "{path}");
            assert!(String::from_utf8_lossy(&refused.body).contains("LOOPBACK_REQUIRED"));
            let served = respond(&request, loopback, &storage, &dir, &control, None);
            assert_eq!(served.status, "200 OK", "{path}");
        }
        // Existing routes keep serving the phone page's LAN listener.
        let recordings = respond(
            &get("/recordings", &bearer),
            lan,
            &storage,
            &dir,
            &control,
            None,
        );
        assert_eq!(recordings.status, "200 OK");
    }

    #[test]
    fn cli_read_commands_against_an_in_process_api() {
        let (dir, storage) = open_genesis();
        seed_reads(&storage, &dir);
        let listener = spawn_acceptance_listener(Arc::new(storage), dir, cli_control(), None);
        let url = format!("{}/#{CLI_TOKEN}", listener.base_url);
        let url = Some(url.as_str());

        let (code, out, err) = run_cli("project list", url);
        assert_eq!((code, err.as_str()), (0, ""));
        assert!(out.starts_with("ID  "), "{out}");
        assert!(out.contains("Standup") && out.contains("Empty"), "{out}");

        let (code, out, _) = run_cli("project list --json", url);
        assert_eq!(code, 0);
        let parsed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed["ok"], true);
        assert_eq!(parsed["data"]["items"][0]["id"], "p1");

        let (code, out, _) = run_cli("transcript show --project-id p1", url);
        assert_eq!(code, 0);
        assert_eq!(
            out,
            "[00:01:01.000] Unknown speaker: imported words\n[00:00:01.000] Ann: live words\n"
        );
        let (code, out, _) = run_cli("transcript show --project-id p1 --json", url);
        assert_eq!(code, 0);
        let parsed: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed["data"]["segments"].as_array().unwrap().len(), 2);

        let (code, out, _) = run_cli("job list --status failed", url);
        assert_eq!(code, 0);
        assert!(out.contains("job-new") && !out.contains("job-old"), "{out}");

        let (code, out, _) = run_cli("summary list --project-id p1", url);
        assert_eq!(code, 0);
        assert!(out.contains("== whole_story (sum-1)") && out.contains("Budget talk"));
    }

    #[test]
    fn cli_error_paths_map_to_contract_errors_and_exit_codes() {
        // Server down: a port that was bound and released has no listener.
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let down = format!("http://{}/#{CLI_TOKEN}", free.local_addr().unwrap());
        drop(free);
        let (code, out, err) = run_cli("project list --json", Some(&down));
        assert_eq!(code, crate::cli_client::EXIT_RUNTIME);
        assert!(out.is_empty());
        let error: Value = serde_json::from_str(&err).unwrap();
        assert_eq!(error["error"], "SERVER_UNREACHABLE");
        assert_eq!(error["retryable"], true);

        let (dir, storage) = open_genesis();
        seed_reads(&storage, &dir);
        let listener = spawn_acceptance_listener(Arc::new(storage), dir, cli_control(), None);

        // Unauthorized: a stale token from an earlier desktop launch.
        let stale = format!("{}/#stale0token", listener.base_url);
        let (code, _, err) = run_cli("job list", Some(&stale));
        assert_eq!(code, crate::cli_client::EXIT_UNAUTHORIZED);
        assert!(
            err.starts_with("error: the local API rejected the token"),
            "{err}"
        );
        assert!(!err.contains("stale0token"));

        // Not found: an unknown project.
        let url = format!("{}/#{CLI_TOKEN}", listener.base_url);
        for line in [
            "transcript show --project-id nope --json",
            "summary list --project-id nope --json",
        ] {
            let (code, out, err) = run_cli(line, Some(&url));
            assert_eq!(code, crate::cli_client::EXIT_NOT_FOUND, "{line}");
            assert!(out.is_empty());
            let error: Value = serde_json::from_str(&err).unwrap();
            assert_eq!(error["ok"], false);
            assert_eq!(error["error"], "NOT_FOUND");
            assert_eq!(error["retryable"], false);
        }

        // A non-loopback connect URL is refused before any connection.
        let (code, _, err) = run_cli("project list", Some("http://192.168.1.9:4319/#abc"));
        assert_eq!(code, crate::cli_client::EXIT_USAGE);
        assert!(err.contains("127.0.0.1"), "{err}");
    }
}
