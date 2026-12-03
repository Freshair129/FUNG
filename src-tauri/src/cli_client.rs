//! Read-only `fung-cli` commands over the loopback local API.
//!
//! The CLI does not open the ledger for these commands: it calls the same
//! local API the web dashboard uses (`contracts/fung-cli-v1.yaml` rule 1), so
//! auth and scoping stay in one place (`local_api.rs`).
//!
//! The per-launch token is never persisted by the desktop, so the user hands
//! the CLI the connect URL (`http://127.0.0.1:PORT/#TOKEN`) through the
//! `FUNG_CONNECT_URL` environment variable. It is read from the environment
//! only, never from a flag, so it does not show up in the process list; and it
//! is never printed, not even in errors.
//!
//! Only commands the CLI contract defines and that map to a read-only route
//! are here: `project list`, `transcript show`, `job list`, `summary list`.
//! See `docs/plans/2026-12-03-fung-cli-read-commands.md`.

use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::time::Duration;

/// Environment variable holding the desktop's connect URL.
pub const CONNECT_URL_ENV: &str = "FUNG_CONNECT_URL";

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const IO_TIMEOUT: Duration = Duration::from_secs(30);
/// A transcript of a very long meeting is a few MB; anything far larger is
/// not this API.
const MAX_RESPONSE_BYTES: u64 = 64 * 1024 * 1024;

/// Exit codes. The contract only requires non-zero on error; the split below
/// is fixed in the plan so scripts can tell the cases apart.
pub const EXIT_OK: i32 = 0;
pub const EXIT_RUNTIME: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_UNAUTHORIZED: i32 = 3;
pub const EXIT_NOT_FOUND: i32 = 4;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    ProjectList,
    TranscriptShow {
        project_id: String,
    },
    JobList {
        project_id: Option<String>,
        status: Option<String>,
    },
    SummaryList {
        project_id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    pub command: Command,
    pub json: bool,
}

/// A failure, already classified for the exit code and the contract's
/// `standard_error` shape. `message` never contains the token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliError {
    pub code: &'static str,
    pub message: String,
    pub retryable: bool,
    pub exit: i32,
}

impl CliError {
    fn usage(message: impl Into<String>) -> Self {
        Self {
            code: "USAGE",
            message: message.into(),
            retryable: false,
            exit: EXIT_USAGE,
        }
    }
}

pub const USAGE: &str = "\
FUNG CLI
Usage:
  fung-cli health [genesis-path]
  fung-cli project list [--json]
  fung-cli transcript show --project-id <id> [--json]
  fung-cli job list [--project-id <id>] [--status <value>] [--json]
  fung-cli summary list --project-id <id> [--json]

Read commands need the desktop's connect URL in FUNG_CONNECT_URL
(copy it from the desktop's local API panel: http://127.0.0.1:PORT/#TOKEN).";

/// Ids and filter values are uuid-like or enum words; anything else is
/// rejected before it reaches a request line.
fn valid_value(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':'))
}

/// Parses `[group, action, flags...]` for the read commands.
pub fn parse_args(args: &[String]) -> Result<Invocation, CliError> {
    let (group, action) = match args {
        [group, action, ..] => (group.as_str(), action.as_str()),
        _ => return Err(CliError::usage("missing command")),
    };
    let mut json = false;
    let mut project_id = None;
    let mut status = None;
    let mut rest = args[2..].iter();
    while let Some(flag) = rest.next() {
        let mut value = |name: &str| -> Result<String, CliError> {
            let value = rest
                .next()
                .ok_or_else(|| CliError::usage(format!("{name} needs a value")))?;
            if value.starts_with("--") || !valid_value(value) {
                return Err(CliError::usage(format!("invalid value for {name}")));
            }
            Ok(value.clone())
        };
        match flag.as_str() {
            "--json" => json = true,
            "--project-id" => project_id = Some(value("--project-id")?),
            "--status" => status = Some(value("--status")?),
            other => return Err(CliError::usage(format!("unknown option: {other}"))),
        }
    }
    let require_project = |project_id: Option<String>| {
        project_id.ok_or_else(|| CliError::usage("--project-id is required"))
    };
    let reject = |present: bool, name: &str| {
        if present {
            Err(CliError::usage(format!(
                "{name} is not an option of {group} {action}"
            )))
        } else {
            Ok(())
        }
    };
    let command = match (group, action) {
        ("project", "list") => {
            reject(project_id.is_some(), "--project-id")?;
            reject(status.is_some(), "--status")?;
            Command::ProjectList
        }
        ("transcript", "show") => {
            reject(status.is_some(), "--status")?;
            Command::TranscriptShow {
                project_id: require_project(project_id)?,
            }
        }
        ("job", "list") => Command::JobList { project_id, status },
        ("summary", "list") => {
            reject(status.is_some(), "--status")?;
            Command::SummaryList {
                project_id: require_project(project_id)?,
            }
        }
        _ => {
            return Err(CliError::usage(format!(
                "unknown command: {group} {action}"
            )))
        }
    };
    Ok(Invocation { command, json })
}

/// Where the local API listens and the token that unlocks it.
#[derive(Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub addr: SocketAddr,
    token: String,
}

impl std::fmt::Debug for Endpoint {
    // The token never reaches a log or a panic message.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("addr", &self.addr)
            .field("token", &"<redacted>")
            .finish()
    }
}

/// Parses `http://HOST:PORT/#TOKEN`. Only loopback hosts are accepted, and
/// `localhost` is pinned to `127.0.0.1` rather than resolved.
pub fn parse_connect_url(url: &str) -> Result<Endpoint, CliError> {
    let invalid = |why: &str| CliError {
        code: "CONNECT_URL_INVALID",
        message: format!("{CONNECT_URL_ENV} is not a valid connect URL: {why}"),
        retryable: false,
        exit: EXIT_USAGE,
    };
    let rest = url
        .trim()
        .strip_prefix("http://")
        .ok_or_else(|| invalid("expected http://127.0.0.1:PORT/#TOKEN"))?;
    let (authority, fragment) = rest
        .split_once('#')
        .ok_or_else(|| invalid("missing #TOKEN"))?;
    let authority = authority.strip_suffix('/').unwrap_or(authority);
    if authority.contains('/') || authority.contains('@') || authority.contains('?') {
        return Err(invalid("unexpected path or credentials"));
    }
    let (host, port) = authority
        .rsplit_once(':')
        .ok_or_else(|| invalid("missing port"))?;
    let port: u16 = port
        .parse()
        .ok()
        .filter(|port| *port != 0)
        .ok_or_else(|| invalid("bad port"))?;
    let ip = match host {
        "127.0.0.1" | "localhost" => IpAddr::V4(Ipv4Addr::LOCALHOST),
        "[::1]" => IpAddr::V6(Ipv6Addr::LOCALHOST),
        _ => {
            return Err(CliError {
                code: "LOOPBACK_REQUIRED",
                message: format!("{CONNECT_URL_ENV} must point at 127.0.0.1, localhost or [::1]"),
                retryable: false,
                exit: EXIT_USAGE,
            })
        }
    };
    let token = fragment.trim();
    if token.is_empty() || !token.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(invalid("bad token"));
    }
    Ok(Endpoint {
        addr: SocketAddr::new(ip, port),
        token: token.to_string(),
    })
}

/// The request path for a command, with filters as a query string.
pub fn request_path(command: &Command) -> String {
    match command {
        Command::ProjectList => "/projects".to_string(),
        Command::TranscriptShow { project_id } => format!("/transcripts/{project_id}"),
        Command::SummaryList { project_id } => format!("/summaries/{project_id}"),
        Command::JobList { project_id, status } => {
            let query: Vec<String> = [("project_id", project_id), ("status", status)]
                .into_iter()
                .filter_map(|(key, value)| value.as_ref().map(|value| format!("{key}={value}")))
                .collect();
            if query.is_empty() {
                "/jobs".to_string()
            } else {
                format!("/jobs?{}", query.join("&"))
            }
        }
    }
}

/// One `GET` over loopback, returning the parsed JSON body on `200`.
pub fn get_json(endpoint: &Endpoint, path: &str) -> Result<Value, CliError> {
    let unreachable = || {
        CliError {
        code: "SERVER_UNREACHABLE",
        message: format!(
            "cannot reach the FUNG local API at {}; is the desktop running with the local API started?",
            endpoint.addr
        ),
        retryable: true,
        exit: EXIT_RUNTIME,
    }
    };
    let broken = |why: &str| CliError {
        code: "BAD_RESPONSE",
        message: format!("unexpected response from the local API: {why}"),
        retryable: true,
        exit: EXIT_RUNTIME,
    };
    let mut stream =
        TcpStream::connect_timeout(&endpoint.addr, CONNECT_TIMEOUT).map_err(|_| unreachable())?;
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let head = format!(
        "GET {path} HTTP/1.1\r\nHost: {}\r\nAuthorization: Bearer {}\r\nAccept: application/json\r\nConnection: close\r\n\r\n",
        endpoint.addr, endpoint.token
    );
    stream
        .write_all(head.as_bytes())
        .map_err(|_| unreachable())?;
    let mut raw = Vec::new();
    // One byte past the cap tells a response that hit the cap from one that
    // happens to end exactly on it.
    stream
        .take(MAX_RESPONSE_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|_| broken("read failed"))?;
    if raw.len() as u64 > MAX_RESPONSE_BYTES {
        return Err(broken("response exceeds the size limit"));
    }
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| broken("no header terminator"))?;
    let head = String::from_utf8_lossy(&raw[..split]);
    let status: u16 = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| broken("no status line"))?;
    let parsed = serde_json::from_slice::<Value>(&raw[split + 4..]);
    if status == 200 {
        // A success must carry a whole JSON document; anything else (a
        // truncated or garbled body) is not data to print with exit 0.
        return parsed.map_err(|_| broken("body is not valid JSON"));
    }
    let body = parsed.unwrap_or(Value::Null);
    let server_code = body.get("error").and_then(Value::as_str);
    let detail = body
        .get("detail")
        .and_then(Value::as_str)
        .map(|detail| format!(": {detail}"))
        .unwrap_or_default();
    match status {
        400 => Err(CliError {
            code: "INVALID_ARGUMENT",
            message: format!("the local API rejected the request{detail}"),
            retryable: false,
            exit: EXIT_USAGE,
        }),
        401 => Err(CliError {
            code: "AUTH_REQUIRED",
            message: format!(
                "the local API rejected the token; copy a fresh connect URL into {CONNECT_URL_ENV} (the token changes on every desktop launch)"
            ),
            retryable: false,
            exit: EXIT_UNAUTHORIZED,
        }),
        403 => Err(CliError {
            code: "LOOPBACK_REQUIRED",
            message: "the local API serves these reads on loopback only".to_string(),
            retryable: false,
            exit: EXIT_UNAUTHORIZED,
        }),
        404 => Err(CliError {
            code: "NOT_FOUND",
            message: format!("not found{detail}"),
            retryable: false,
            exit: EXIT_NOT_FOUND,
        }),
        _ => Err(CliError {
            code: "SERVER_ERROR",
            message: format!(
                "local API answered {status} {}{detail}",
                server_code.unwrap_or("")
            ),
            retryable: status >= 500,
            exit: EXIT_RUNTIME,
        }),
    }
}

/// Strips control characters so server-supplied text (transcripts, names)
/// cannot move the cursor, retitle the terminal or break table rows.
/// Newline and tab survive only when `keep_layout` is set.
fn clean(input: &str, keep_layout: bool) -> String {
    input
        .chars()
        .map(|c| {
            if c.is_control() && !(keep_layout && (c == '\n' || c == '\t')) {
                ' '
            } else {
                c
            }
        })
        .collect()
}

fn text(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => clean(text, false),
        Some(Value::Null) | None => "-".to_string(),
        Some(other) => other.to_string(),
    }
}

fn items(data: &Value, key: &str) -> Vec<Value> {
    data.get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Left-aligned columns separated by two spaces; the last column is not
/// padded so long names do not leave trailing whitespace.
fn table(header: &[&str], rows: &[Vec<String>]) -> String {
    let mut widths: Vec<usize> = header.iter().map(|title| title.chars().count()).collect();
    for row in rows {
        for (index, cell) in row.iter().enumerate() {
            widths[index] = widths[index].max(cell.chars().count());
        }
    }
    let line = |cells: Vec<String>| {
        let last = cells.len() - 1;
        cells
            .into_iter()
            .enumerate()
            .map(|(index, cell)| {
                if index == last {
                    cell
                } else {
                    let pad = widths[index] - cell.chars().count();
                    format!("{cell}{}", " ".repeat(pad))
                }
            })
            .collect::<Vec<_>>()
            .join("  ")
    };
    let mut out = line(header.iter().map(|title| title.to_string()).collect());
    for row in rows {
        out.push('\n');
        out.push_str(&line(row.clone()));
    }
    out
}

/// `HH:MM:SS.mmm` for a millisecond offset.
pub fn timestamp(ms: i64) -> String {
    let ms = ms.max(0);
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

/// Human-mode rendering of a successful payload.
pub fn format_human(command: &Command, data: &Value) -> String {
    clean(&format_human_raw(command, data), true)
}

fn format_human_raw(command: &Command, data: &Value) -> String {
    match command {
        Command::ProjectList => {
            let rows: Vec<Vec<String>> = items(data, "items")
                .iter()
                .map(|project| {
                    vec![
                        text(project, "id"),
                        text(project, "updated_at"),
                        text(project, "name"),
                    ]
                })
                .collect();
            if rows.is_empty() {
                "No projects.".to_string()
            } else {
                table(&["ID", "UPDATED", "NAME"], &rows)
            }
        }
        Command::JobList { .. } => {
            let rows: Vec<Vec<String>> = items(data, "items")
                .iter()
                .map(|job| {
                    vec![
                        text(job, "id"),
                        text(job, "type"),
                        text(job, "status"),
                        format!("{}%", text(job, "progress")),
                        text(job, "project_id"),
                    ]
                })
                .collect();
            if rows.is_empty() {
                "No jobs.".to_string()
            } else {
                table(&["ID", "TYPE", "STATUS", "PROGRESS", "PROJECT"], &rows)
            }
        }
        Command::TranscriptShow { .. } => {
            let names: std::collections::HashMap<String, String> = items(data, "speakers")
                .iter()
                .filter_map(|speaker| {
                    Some((
                        speaker.get("id")?.as_str()?.to_string(),
                        speaker.get("display_name")?.as_str()?.to_string(),
                    ))
                })
                .collect();
            let lines: Vec<String> = items(data, "segments")
                .iter()
                .map(|segment| {
                    let speaker = segment
                        .get("speaker_id")
                        .and_then(Value::as_str)
                        .and_then(|id| names.get(id))
                        .map(String::as_str)
                        .unwrap_or("Unknown speaker");
                    let start = segment.get("start_ms").and_then(Value::as_i64).unwrap_or(0);
                    let words = segment.get("text").and_then(Value::as_str).unwrap_or("");
                    format!("[{}] {speaker}: {}", timestamp(start), words.trim())
                })
                .collect();
            if lines.is_empty() {
                "No transcript segments.".to_string()
            } else {
                lines.join("\n")
            }
        }
        Command::SummaryList { .. } => {
            let blocks: Vec<String> = items(data, "items")
                .iter()
                .map(|summary| {
                    let evidence = summary
                        .get("evidence_refs")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len);
                    format!(
                        "== {} ({}) — {evidence} evidence ref(s)\n{}",
                        text(summary, "kind"),
                        text(summary, "id"),
                        text(summary, "content").trim()
                    )
                })
                .collect();
            if blocks.is_empty() {
                "No summaries.".to_string()
            } else {
                blocks.join("\n\n")
            }
        }
    }
}

fn report_error(error: &CliError, json_mode: bool, err: &mut dyn Write) -> i32 {
    if json_mode {
        let _ = writeln!(
            err,
            "{}",
            json!({"ok": false, "error": error.code, "message": error.message, "retryable": error.retryable})
        );
    } else {
        let _ = writeln!(err, "error: {}", error.message);
        if error.code == "USAGE" {
            let _ = writeln!(err, "\n{USAGE}");
        }
    }
    error.exit
}

/// Runs one read command. `args` excludes the program name; `connect_url` is
/// the value of [`CONNECT_URL_ENV`], passed in so tests need no process env.
pub fn run(
    args: &[String],
    connect_url: Option<&str>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let json_mode = args.iter().enumerate().any(|(i, arg)| {
        arg == "--json" && (i < 2 || !args[i - 1].starts_with("--") || args[i - 1] == "--json")
    });
    let invocation = match parse_args(args) {
        Ok(invocation) => invocation,
        Err(error) => return report_error(&error, json_mode, err),
    };
    let endpoint = match connect_url.filter(|url| !url.trim().is_empty()) {
        Some(url) => match parse_connect_url(url) {
            Ok(endpoint) => endpoint,
            Err(error) => return report_error(&error, json_mode, err),
        },
        None => {
            let error = CliError {
                code: "CONNECT_URL_MISSING",
                message: format!(
                    "set {CONNECT_URL_ENV} to the connect URL shown by the desktop (http://127.0.0.1:PORT/#TOKEN)"
                ),
                retryable: false,
                exit: EXIT_USAGE,
            };
            return report_error(&error, json_mode, err);
        }
    };
    match get_json(&endpoint, &request_path(&invocation.command)) {
        Ok(data) => {
            if invocation.json {
                let _ = writeln!(out, "{}", json!({"ok": true, "data": data}));
            } else {
                let _ = writeln!(out, "{}", format_human(&invocation.command, &data));
            }
            EXIT_OK
        }
        Err(error) => report_error(&error, json_mode, err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn human_output_strips_terminal_control_characters() {
        let data = json!({"items": [{
            "id": "p1",
            "updated_at": "t",
            "name": "evil\u{1b}[2J\nname",
            "storage_path": "-"
        }]});
        let out = format_human(&Command::ProjectList, &data);
        assert!(!out.contains('\u{1b}'));
        assert_eq!(
            out.lines().count(),
            2,
            "newline in a name must not add a row"
        );
    }

    #[test]
    fn flag_values_cannot_swallow_the_next_flag() {
        assert!(parse_args(&args("job list --project-id --status failed")).is_err());
    }

    #[test]
    fn parses_each_read_command() {
        assert_eq!(
            parse_args(&args("project list")).unwrap(),
            Invocation {
                command: Command::ProjectList,
                json: false
            }
        );
        assert_eq!(
            parse_args(&args("transcript show --project-id p1 --json")).unwrap(),
            Invocation {
                command: Command::TranscriptShow {
                    project_id: "p1".into()
                },
                json: true
            }
        );
        assert_eq!(
            parse_args(&args("job list --status failed --project-id p-1")).unwrap(),
            Invocation {
                command: Command::JobList {
                    project_id: Some("p-1".into()),
                    status: Some("failed".into())
                },
                json: false
            }
        );
        assert_eq!(
            parse_args(&args("job list")).unwrap().command,
            Command::JobList {
                project_id: None,
                status: None
            }
        );
        assert_eq!(
            parse_args(&args("summary list --json --project-id sum:1"))
                .unwrap()
                .command,
            Command::SummaryList {
                project_id: "sum:1".into()
            }
        );
    }

    #[test]
    fn rejects_bad_usage_with_the_usage_exit_code() {
        for line in [
            "project",
            "project create --name x",
            "record start --project-id p1",
            "export create --project-id p1 --kind txt",
            "transcript show",
            "summary list",
            "transcript show --project-id",
            "transcript show --project-id ../etc",
            "transcript show --project-id a/b",
            "job list --project-id p1&status=x",
            "project list --project-id p1",
            "summary list --project-id p1 --status x",
            "job list --verbose",
        ] {
            let error = parse_args(&args(line)).expect_err(line);
            assert_eq!(error.exit, EXIT_USAGE, "{line}");
            assert_eq!(error.code, "USAGE", "{line}");
        }
    }

    #[test]
    fn connect_url_accepts_loopback_only_and_hides_the_token() {
        let endpoint = parse_connect_url("http://127.0.0.1:4319/#abc123").unwrap();
        assert_eq!(endpoint.addr, "127.0.0.1:4319".parse().unwrap());
        assert!(!format!("{endpoint:?}").contains("abc123"));
        assert_eq!(
            parse_connect_url("http://localhost:9/#t").unwrap().addr,
            "127.0.0.1:9".parse().unwrap()
        );
        assert_eq!(
            parse_connect_url("http://[::1]:9#t").unwrap().addr,
            "[::1]:9".parse().unwrap()
        );
        for (url, code) in [
            ("http://192.168.1.2:9/#t", "LOOPBACK_REQUIRED"),
            ("http://example.com:9/#t", "LOOPBACK_REQUIRED"),
            ("http://0.0.0.0:9/#t", "LOOPBACK_REQUIRED"),
            ("https://127.0.0.1:9/#t", "CONNECT_URL_INVALID"),
            ("http://127.0.0.1:9/", "CONNECT_URL_INVALID"),
            ("http://127.0.0.1/#t", "CONNECT_URL_INVALID"),
            ("http://127.0.0.1:0/#t", "CONNECT_URL_INVALID"),
            ("http://127.0.0.1:9/#", "CONNECT_URL_INVALID"),
            ("http://127.0.0.1:9/x#t", "CONNECT_URL_INVALID"),
            ("http://u@127.0.0.1:9/#t", "CONNECT_URL_INVALID"),
            ("http://127.0.0.1:9/#t\r\nX: y", "CONNECT_URL_INVALID"),
        ] {
            let error = parse_connect_url(url).expect_err(url);
            assert_eq!(error.code, code, "{url}");
            assert!(!error.message.contains("#t"), "{url}");
        }
    }

    #[test]
    fn request_paths_follow_the_local_api_contract() {
        assert_eq!(request_path(&Command::ProjectList), "/projects");
        assert_eq!(
            request_path(&Command::TranscriptShow {
                project_id: "p1".into()
            }),
            "/transcripts/p1"
        );
        assert_eq!(
            request_path(&Command::SummaryList {
                project_id: "p1".into()
            }),
            "/summaries/p1"
        );
        assert_eq!(
            request_path(&Command::JobList {
                project_id: None,
                status: None
            }),
            "/jobs"
        );
        assert_eq!(
            request_path(&Command::JobList {
                project_id: Some("p1".into()),
                status: Some("failed".into())
            }),
            "/jobs?project_id=p1&status=failed"
        );
    }

    #[test]
    fn formats_human_output() {
        let projects = json!({"items": [
            {"id": "p1", "name": "Standup", "updated_at": "2026-12-01T00:00:00Z", "storage_path": "C:/x"},
            {"id": "p22", "name": "Planning", "updated_at": null}
        ]});
        assert_eq!(
            format_human(&Command::ProjectList, &projects),
            "ID   UPDATED               NAME\np1   2026-12-01T00:00:00Z  Standup\np22  -                     Planning"
        );
        assert_eq!(
            format_human(&Command::ProjectList, &json!({"items": []})),
            "No projects."
        );

        let jobs = json!({"items": [{"id": "j1", "type": "transcript.transcribe", "status": "failed", "progress": 40, "project_id": "p1"}]});
        let rendered = format_human(
            &Command::JobList {
                project_id: None,
                status: None,
            },
            &jobs,
        );
        assert!(rendered.starts_with("ID  TYPE"), "{rendered}");
        assert!(rendered.contains("j1  transcript.transcribe  failed  40%"));

        let transcript = json!({
            "speakers": [{"id": "s1", "display_name": "Ann"}],
            "segments": [
                {"speaker_id": "s1", "start_ms": 3_723_004, "text": " hello "},
                {"speaker_id": null, "start_ms": 5, "text": "who?"}
            ]
        });
        assert_eq!(
            format_human(
                &Command::TranscriptShow {
                    project_id: "p1".into()
                },
                &transcript
            ),
            "[01:02:03.004] Ann: hello\n[00:00:00.005] Unknown speaker: who?"
        );

        let summaries = json!({"items": [{"id": "sum:1", "kind": "whole_story", "content": "Budget talk\n", "evidence_refs": ["seg-1", "seg-2"]}]});
        assert_eq!(
            format_human(
                &Command::SummaryList {
                    project_id: "p1".into()
                },
                &summaries
            ),
            "== whole_story (sum:1) — 2 evidence ref(s)\nBudget talk"
        );
    }

    /// Serves one canned HTTP response on a loopback port and returns a
    /// connect URL for it.
    fn canned_server(response: &'static [u8]) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut head = [0_u8; 1024];
            let _ = stream.read(&mut head);
            let _ = stream.write_all(response);
        });
        format!("http://{addr}/#tok")
    }

    #[test]
    fn a_success_with_a_broken_body_is_bad_response_not_exit_zero() {
        for response in [
            &b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{\"items\": [{\"id\""[..],
            &b"HTTP/1.1 200 OK\r\n\r\nnot json"[..],
        ] {
            let url = canned_server(response);
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = run(&args("project list --json"), Some(&url), &mut out, &mut err);
            assert_eq!(code, EXIT_RUNTIME);
            assert!(out.is_empty());
            let error: Value = serde_json::from_slice(&err).unwrap();
            assert_eq!(error["error"], "BAD_RESPONSE");
        }
    }

    #[test]
    fn a_rejected_filter_is_a_usage_error() {
        let url = canned_server(
            b"HTTP/1.1 400 Bad Request\r\n\r\n{\"error\":\"INVALID_FILTER\",\"detail\":\"unknown status filter value\"}",
        );
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(
            &args("job list --status bogus"),
            Some(&url),
            &mut out,
            &mut err,
        );
        assert_eq!(code, EXIT_USAGE);
        assert!(String::from_utf8(err)
            .unwrap()
            .contains("unknown status filter value"));
    }

    #[test]
    fn missing_connect_url_is_a_usage_error_and_json_errors_use_the_contract_shape() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args("project list --json"), None, &mut out, &mut err);
        assert_eq!(code, EXIT_USAGE);
        assert!(out.is_empty());
        let error: Value = serde_json::from_slice(&err).unwrap();
        assert_eq!(error["ok"], false);
        assert_eq!(error["error"], "CONNECT_URL_MISSING");
        assert_eq!(error["retryable"], false);
        assert!(error["message"].is_string());
    }
}
