//! Log on disk (ENG-07).
//!
//! A release build is a Windows GUI program, so anything written to stderr is
//! lost. [`log_line!`] writes each message to stderr (for developers) and to a
//! small rotating file under the app data folder.
//!
//! Only redacted text reaches the file: paths, URLs beyond their host, email
//! addresses, tokens and the Windows user name are replaced. Text that did not
//! originate in FUNG (worker stderr, panic messages) can quote a transcript, so
//! it goes through [`external_text`], which also drops non-ASCII and quoted
//! content.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub(crate) const LOG_FILE: &str = "fung.log";
const MAX_FILE_BYTES: u64 = 1024 * 1024;
const KEPT_OLD_FILES: usize = 4;
const MAX_LINE_CHARS: usize = 2000;

macro_rules! log_line {
    ($($arg:tt)*) => {
        $crate::logging::write(format_args!($($arg)*))
    };
}
pub(crate) use log_line;

struct Sink {
    dir: PathBuf,
    user: Option<String>,
}

static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();

/// Starts writing to `dir` and records panics there. Later calls do nothing.
pub(crate) fn init(dir: PathBuf) {
    if let Err(error) = fs::create_dir_all(&dir) {
        eprintln!("[log] cannot create the log folder: {error}");
        return;
    }
    let user = std::env::var("USERNAME").ok();
    if SINK.set(Mutex::new(Sink { dir, user })).is_err() {
        return;
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .copied()
            .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
            .unwrap_or("no message");
        let location = info
            .location()
            .map(|at| format!("{}:{}", at.file(), at.line()))
            .unwrap_or_default();
        append(&format!("[panic] {location}: {}", external_text(message)));
        previous(info);
    }));
}

pub(crate) fn write(message: std::fmt::Arguments<'_>) {
    let message = message.to_string();
    // Not `eprintln!`, which panics when stderr is closed.
    let _ = writeln!(std::io::stderr(), "{message}");
    append(&message);
}

fn append(message: &str) {
    let Some(sink) = SINK.get() else {
        return;
    };
    // A panic while the lock is held must still be recorded.
    let sink = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let line = format!(
        "{} {}\n",
        chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%.3f%:z"),
        redact(message, sink.user.as_deref()).replace('\n', "\n    "),
    );
    // Logging must never take the app down, so a failed write is dropped.
    let _ = append_rotating(&sink.dir, &line, MAX_FILE_BYTES);
}

fn old_file(dir: &Path, index: usize) -> PathBuf {
    dir.join(format!("fung.{index}.log"))
}

/// Every log file that may exist, newest first. Nothing else is ever exported.
pub(crate) fn log_files(dir: &Path) -> Vec<PathBuf> {
    std::iter::once(dir.join(LOG_FILE))
        .chain((1..=KEPT_OLD_FILES).map(|index| old_file(dir, index)))
        .collect()
}

fn append_rotating(dir: &Path, line: &str, max_bytes: u64) -> std::io::Result<()> {
    let current = dir.join(LOG_FILE);
    let size = fs::metadata(&current).map(|meta| meta.len()).unwrap_or(0);
    if size > 0 && size + line.len() as u64 > max_bytes {
        for index in (1..KEPT_OLD_FILES).rev() {
            let from = old_file(dir, index);
            if from.exists() {
                fs::rename(from, old_file(dir, index + 1))?;
            }
        }
        fs::rename(&current, old_file(dir, 1))?;
    }
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(current)?
        .write_all(line.as_bytes())
}

/// For text FUNG did not write. It may quote what was said in a meeting, so
/// non-ASCII runs and quoted spans are removed as well as the usual redaction.
pub(crate) fn external_text(text: &str) -> String {
    let mut output = String::new();
    for (index, line) in text.lines().enumerate() {
        if index > 0 {
            output.push('\n');
        }
        output.push_str(&strip_line(line));
    }
    output
}

fn strip_line(line: &str) -> String {
    // A backtick span is how Rust quotes the offending string in a panic.
    let mut unquoted = String::new();
    for (index, part) in line.split('`').enumerate() {
        if index % 2 == 1 {
            unquoted.push_str("`<text>`");
        } else {
            unquoted.push_str(part);
        }
    }
    let mut output = String::new();
    let mut hidden = false;
    for character in unquoted.chars() {
        if character.is_ascii() {
            output.push(character);
            hidden = false;
        } else if !hidden {
            output.push_str("<text>");
            hidden = true;
        }
    }
    output
}

/// Removes what must not leave the machine from one message.
pub(crate) fn redact(message: &str, user: Option<&str>) -> String {
    let mut output = String::new();
    for (index, line) in message.split('\n').enumerate() {
        if index > 0 {
            output.push('\n');
        }
        let line = redact_urls(line.trim_end_matches('\r'));
        let line = redact_paths(&line);
        let line = redact_words(&line);
        let line = match user {
            Some(user) if user.len() >= 3 => replace_ignoring_case(&line, user, "<user>"),
            _ => line,
        };
        if line.chars().count() > MAX_LINE_CHARS {
            output.extend(line.chars().take(MAX_LINE_CHARS));
            output.push('…');
        } else {
            output.push_str(&line);
        }
    }
    output
}

fn replace_ignoring_case(text: &str, needle: &str, with: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let needle = needle.to_ascii_lowercase();
    let mut output = String::new();
    let mut done = 0;
    for (start, found) in lower.match_indices(&needle) {
        output.push_str(&text[done..start]);
        output.push_str(with);
        done = start + found.len();
    }
    output.push_str(&text[done..]);
    output
}

/// Keeps the scheme and host of a URL. A path or query can hold a meeting code
/// or a token.
fn redact_urls(line: &str) -> String {
    let mut output = String::new();
    let mut rest = line;
    while let Some(marker) = rest.find("://") {
        let scheme_start = rest[..marker]
            .rfind(|c: char| !(c.is_ascii_alphanumeric() || "+-.".contains(c)))
            .map(|at| at + rest[at..].chars().next().map_or(1, char::len_utf8))
            .unwrap_or(0);
        let after = &rest[marker + 3..];
        let end = after
            .find(|c: char| c.is_whitespace() || "\"'<>)".contains(c))
            .unwrap_or(after.len());
        let target = &after[..end];
        let scheme = &rest[scheme_start..marker];
        output.push_str(&rest[..scheme_start]);
        if scheme.eq_ignore_ascii_case("file") {
            output.push_str("<path>");
        } else {
            let authority_end = target.find(['/', '?', '#']).unwrap_or(target.len());
            let authority = &target[..authority_end];
            let host = authority.rsplit('@').next().unwrap_or(authority);
            output.push_str(scheme);
            output.push_str("://");
            output.push_str(host);
            if target.len() > authority_end + 1 {
                output.push_str("/…");
            }
        }
        rest = &after[end..];
    }
    output.push_str(rest);
    output
}

/// Length of the prefix that marks an absolute path at `at`, if there is one.
fn path_prefix(bytes: &[u8], at: usize) -> Option<usize> {
    let rest = &bytes[at..];
    let after_word = at > 0 && bytes[at - 1].is_ascii_alphanumeric();
    let slashes = rest.iter().take_while(|&&byte| byte == b'\\').count();
    if slashes >= 2 {
        let mut length = slashes;
        if matches!(rest.get(length), Some(b'?' | b'.')) {
            // `\\?\C:\`: its `?` and `:` would otherwise end the path at once.
            length += 1;
            length += rest[length..]
                .iter()
                .take_while(|&&byte| byte == b'\\')
                .count();
            if rest.get(length + 1) == Some(&b':') {
                length += 2;
            }
            return Some(length);
        }
        return rest
            .get(length)
            .is_some_and(|&byte| !after_word && (byte.is_ascii_alphanumeric() || byte >= 0x80))
            .then_some(length);
    }
    if !after_word
        && rest.len() >= 3
        && rest[0].is_ascii_alphabetic()
        && rest[1] == b':'
        && (rest[2] == b'\\' || rest[2] == b'/')
    {
        return Some(3);
    }
    ["/Users/", "/home/", "/data/user/", "/storage/emulated/"]
        .iter()
        .find(|prefix| rest.starts_with(prefix.as_bytes()))
        .map(|prefix| prefix.len())
}

/// Replaces absolute paths. A Windows path may contain spaces, so it runs until
/// a character no file name can hold; taking too much is the safe mistake.
fn redact_paths(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut output = String::new();
    let mut copied = 0;
    let mut at = 0;
    while at < bytes.len() {
        let Some(prefix) = line
            .is_char_boundary(at)
            .then(|| path_prefix(bytes, at))
            .flatten()
        else {
            at += 1;
            continue;
        };
        let start_of_rest = at + prefix;
        let end = line[start_of_rest..]
            .find(|c| "\"<>|*?:\t".contains(c))
            .map_or(line.len(), |found| start_of_rest + found);
        output.push_str(&line[copied..at]);
        output.push_str(&path_label(&line[at..end]));
        copied = end;
        at = end;
    }
    output.push_str(&line[copied..]);
    output
}

/// What is left of a path: a program file's name, or only an extension.
fn path_label(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or("");
    let Some((_, extension)) = name.rsplit_once('.') else {
        return "<path>".to_string();
    };
    if extension.is_empty()
        || extension.len() > 5
        || !extension.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return "<path>".to_string();
    }
    if ["py", "rs", "dll", "exe"].contains(&extension) {
        format!("<path>/{name}")
    } else {
        format!("<path>.{extension}")
    }
}

fn is_word_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || "_-+/=.@%".contains(c)
}

/// Emails, tokens by shape, and whatever follows a word such as `token=`.
fn redact_words(line: &str) -> String {
    let mut output = String::new();
    let mut rest = line;
    // Set when the text so far says the next word is a credential.
    let mut secret_next = false;
    while !rest.is_empty() {
        let start = rest.find(is_word_char).unwrap_or(rest.len());
        output.push_str(&rest[..start]);
        rest = &rest[start..];
        let end = rest.find(|c| !is_word_char(c)).unwrap_or(rest.len());
        let word = &rest[..end];
        rest = &rest[end..];
        if word.is_empty() {
            continue;
        }

        let (key, value) = match word.split_once('=') {
            Some((key, value)) if !value.is_empty() => (Some(key), value),
            _ => (None, word),
        };
        if let Some(key) = key {
            output.push_str(key);
            output.push('=');
        }
        let keyed = secret_next || key.is_some_and(names_a_secret);
        // `Authorization: Bearer x` puts the scheme between the key and value.
        let scheme = value.eq_ignore_ascii_case("bearer") || value.eq_ignore_ascii_case("basic");

        // `password=x` says what it is at any length.
        let assigned = key.is_some_and(names_a_secret);
        if keyed && !scheme && (assigned || value.len() >= 8) {
            output.push_str("<secret>");
        } else if looks_like_email(value) {
            output.push_str("<email>");
        } else if looks_like_token(value) {
            output.push_str("<secret>");
        } else {
            output.push_str(value);
        }

        let separated = rest.trim_start_matches(['"', '\'', ' ']);
        secret_next = value.eq_ignore_ascii_case("bearer")
            || (names_a_secret(value.trim_end_matches('='))
                && (value.ends_with('=') || separated.starts_with([':', '='])));
        // Carry the flag across the separator itself.
        if secret_next {
            let skip = rest.find(is_word_char).unwrap_or(rest.len());
            output.push_str(&rest[..skip]);
            rest = &rest[skip..];
        }
    }
    output
}

fn names_a_secret(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "passphrase",
        "authorization",
        "api_key",
        "apikey",
        "api-key",
    ]
    .iter()
    .any(|name| key.ends_with(name))
        || key == "key"
}

fn looks_like_email(word: &str) -> bool {
    word.split_once('@').is_some_and(|(name, domain)| {
        !name.is_empty() && domain.contains('.') && !domain.starts_with('.')
    })
}

fn looks_like_token(word: &str) -> bool {
    let known_prefix = [
        "sk-",
        "sk_",
        "hf_",
        "ghp_",
        "gho_",
        "github_pat_",
        "xoxb-",
        "xoxp-",
        "eyJ",
        "AIza",
        "AKIA",
        "ya29.",
    ]
    .iter()
    .any(|prefix| word.starts_with(prefix));
    if known_prefix && word.len() >= 12 {
        return true;
    }
    // A long opaque run. Ids are UUIDs, which are useful and not secret.
    word.split(['/', '.']).any(|part| {
        part.len() >= 32
            && uuid::Uuid::try_parse(part).is_err()
            && part.chars().any(|c| c.is_ascii_digit())
            && part.chars().any(|c| c.is_ascii_alphabetic())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> String {
        redact(text, Some("somchai"))
    }

    #[test]
    fn windows_paths_lose_every_folder_and_the_file_name() {
        for input in [
            r"cannot read C:\Users\Somchai Jai\Documents\FUNG\ประชุมลูกค้า.wav: denied",
            r"cannot read \\?\C:\Users\Somchai Jai\Documents\FUNG\ประชุมลูกค้า.wav: denied",
            r"cannot read \\nas\share\ประชุมลูกค้า.wav: denied",
            r"cannot read C:/Users/Somchai Jai/ประชุมลูกค้า.wav: denied",
        ] {
            assert_eq!(clean(input), "cannot read <path>.wav: denied", "{input}");
        }
        let debug = format!("{:?}", PathBuf::from(r"D:\Clients\Acme\minutes"));
        assert_eq!(clean(&debug), "\"<path>\"");
        // What `canonicalize` returns, printed with `{:?}`.
        for verbatim in [r"\\?\C:\Clients\Acme\minutes", r"\\nas\share\Acme"] {
            let debug = format!("{:?}", PathBuf::from(verbatim));
            assert_eq!(clean(&debug), "\"<path>\"", "{debug}");
        }
    }

    #[test]
    fn a_traceback_keeps_the_script_name_and_line() {
        assert_eq!(
            clean(r#"File "C:\Program Files\FUNG\scripts\transcribe_live.py", line 263"#),
            r#"File "<path>/transcribe_live.py", line 263"#
        );
        assert_eq!(clean("open /home/somchai/a.db failed"), "open <path>");
    }

    #[test]
    fn urls_keep_only_scheme_and_host() {
        assert_eq!(
            clean("join https://meet.google.com/abc-defg-hij?authuser=1 failed"),
            "join https://meet.google.com/… failed"
        );
        assert_eq!(
            clean("GET http://admin:hunter2@127.0.0.1:8787#token=abc"),
            "GET http://127.0.0.1:8787/…"
        );
        assert_eq!(clean("file:///C:/Users/somchai/x.wav"), "<path>");
    }

    #[test]
    fn tokens_emails_and_the_user_name_are_replaced() {
        for (input, expected) in [
            (
                "Authorization: Bearer abcdef123456",
                "Authorization: Bearer <secret>",
            ),
            (r#""api_key": "plainvalue99""#, r#""api_key": "<secret>""#),
            ("token=abcdefgh12 expired", "token=<secret> expired"),
            ("password=abc12 refused", "password=<secret> refused"),
            ("HF_TOKEN=hf_abcdefghijklmnop", "HF_TOKEN=<secret>"),
            ("rejected hf_abcdefghijklmnopqrst", "rejected <secret>"),
            (
                "got 9f8b7a6c5d4e3f2a1b0c9d8e7f6a5b4c3d2e1f0a",
                "got <secret>",
            ),
            ("mail boss@example.com now", "mail <email> now"),
            ("profile Somchai missing", "profile <user> missing"),
        ] {
            assert_eq!(clean(input), expected, "{input}");
        }
    }

    #[test]
    fn ordinary_diagnostics_survive() {
        for text in [
            "[jobs] could not claim 3f2b1c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d: busy",
            "[asr-model] download of openthai-ct2 stopped: network",
            "APPLICATION_CAPTURE_BUFFER requested_hns=0 actual_frames=480 rate=48000",
            "[live-worker] warm-up finished after 3.2s",
        ] {
            assert_eq!(clean(text), text);
        }
    }

    #[test]
    fn external_text_drops_speech_and_quoted_strings() {
        assert_eq!(
            external_text("ValueError: สวัสดีครับ วันนี้"),
            "ValueError: <text> <text>"
        );
        assert_eq!(
            external_text("byte index 5 is not a char boundary of `our secret plan`"),
            "byte index 5 is not a char boundary of `<text>`"
        );
    }

    #[test]
    fn long_lines_are_cut() {
        assert_eq!(
            clean(&"a ".repeat(4000)).chars().count(),
            MAX_LINE_CHARS + 1
        );
    }

    #[test]
    fn rotation_keeps_a_bounded_number_of_files() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..20 {
            append_rotating(dir.path(), &format!("line number {index:02}\n"), 40).unwrap();
        }
        let existing: Vec<_> = fs::read_dir(dir.path()).unwrap().collect();
        assert_eq!(existing.len(), KEPT_OLD_FILES + 1);
        assert!(log_files(dir.path()).iter().all(|file| file.is_file()));
        let newest = fs::read_to_string(dir.path().join(LOG_FILE)).unwrap();
        assert!(newest.contains("line number 19"));
    }
}
