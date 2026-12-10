//! Google Meet link handling for local capture.
//!
//! FUNG never opens, joins or contacts a Meet link. The link is text that names
//! the meeting a local recording belongs to, so only its shape is checked. This
//! is the twin of `src/lib/meetLink.ts`; both must accept and reject the same
//! inputs.
//!
//! Spec: docs/specs/2026-12-08-google-meet-local-capture-spec.md (candidate; no requirement id assigned yet).

use std::path::Path;

/// File written next to a live session's chunks. Removing the session folder
/// removes the link with it.
pub(crate) const MEET_SOURCE_FILE: &str = "meet_source.json";

/// Returns the normalized link `https://meet.google.com/xxx-xxxx-xxx` and its code.
pub(crate) fn parse_meet_link(input: &str) -> Result<(String, String), String> {
    let not_meet = || "ลิงก์ Google Meet ไม่ถูกต้อง (รูปแบบ meet.google.com/xxx-xxxx-xxx)".to_string();
    let mut rest = input.trim();
    if let Some(index) = rest.find("://") {
        if !rest[..index].eq_ignore_ascii_case("https") {
            return Err(not_meet());
        }
        rest = &rest[index + 3..];
    }
    if let Some(index) = rest.find(['?', '#']) {
        rest = &rest[..index];
    }
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (host, code) = rest.split_once('/').ok_or_else(not_meet)?;
    if !host.eq_ignore_ascii_case("meet.google.com") || !is_meet_code(code) {
        return Err(not_meet());
    }
    Ok((format!("https://meet.google.com/{code}"), code.to_string()))
}

fn is_meet_code(code: &str) -> bool {
    let parts: Vec<&str> = code.split('-').collect();
    parts.len() == 3
        && [3, 4, 3].iter().zip(&parts).all(|(len, part)| {
            part.len() == *len && part.bytes().all(|byte| byte.is_ascii_lowercase())
        })
}

/// Validates the optional link from the start request. `None` and blank mean no link.
pub(crate) fn normalize_optional(
    input: Option<String>,
) -> Result<Option<(String, String)>, String> {
    match input {
        Some(text) if !text.trim().is_empty() => parse_meet_link(&text).map(Some),
        _ => Ok(None),
    }
}

/// Stores the link beside the session's chunks.
pub(crate) fn write_meet_source(
    session_dir: &Path,
    url: &str,
    code: &str,
    recorded_at: &str,
) -> std::io::Result<()> {
    let body = serde_json::json!({
        "kind": "google_meet_link",
        "url": url,
        "code": code,
        "recordedAt": recorded_at,
    });
    std::fs::write(
        session_dir.join(MEET_SOURCE_FILE),
        serde_json::to_vec_pretty(&body)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_documented_code_format_with_or_without_a_scheme() {
        for input in [
            "https://meet.google.com/abc-defg-hij",
            "meet.google.com/abc-defg-hij",
            "  https://MEET.google.com/abc-defg-hij/  ",
            "https://meet.google.com/abc-defg-hij?authuser=1&pli=1",
            "meet.google.com/abc-defg-hij#x",
        ] {
            let (url, code) = parse_meet_link(input).unwrap_or_else(|e| panic!("{input}: {e}"));
            assert_eq!(url, "https://meet.google.com/abc-defg-hij");
            assert_eq!(code, "abc-defg-hij");
        }
    }

    #[test]
    fn rejects_look_alike_hosts_other_schemes_and_malformed_codes() {
        for input in [
            "https://meet.google.com.evil.example/abc-defg-hij",
            "https://evil.example/meet.google.com/abc-defg-hij",
            "https://meet-google.com/abc-defg-hij",
            "http://meet.google.com/abc-defg-hij",
            "javascript://meet.google.com/abc-defg-hij",
            "https://user@meet.google.com/abc-defg-hij",
            "https://meet.google.com:8443/abc-defg-hij",
            "https://meet.google.com/abc-defg-hij/extra",
            "https://meet.google.com/ABC-DEFG-HIJ",
            "https://meet.google.com/abcdefghij",
            "https://meet.google.com/abc-defg-hi",
            "https://meet.google.com/",
            "https://meet.google.com",
            "abc-defg-hij",
            "",
        ] {
            assert!(parse_meet_link(input).is_err(), "{input} must be rejected");
        }
    }

    /// Same vectors as `tests/meetLink.test.mjs`, so the parsers cannot drift apart.
    #[test]
    fn matches_the_shared_vectors_used_by_the_typescript_parser() {
        let vectors: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("../../tests/fixtures/meetLinkVectors.json"))
                .unwrap();
        assert!(vectors.len() > 20);
        for vector in vectors {
            let name = vector["name"].as_str().unwrap();
            let input = vector["input"].as_str().unwrap();
            match vector["code"].as_str() {
                None => assert!(parse_meet_link(input).is_err(), "{name}: must be rejected"),
                Some(code) => {
                    let (url, parsed) =
                        parse_meet_link(input).unwrap_or_else(|e| panic!("{name}: {e}"));
                    assert_eq!(parsed, code, "{name}");
                    assert_eq!(url, format!("https://meet.google.com/{code}"), "{name}");
                }
            }
        }
    }

    #[test]
    fn a_blank_link_means_no_link_and_a_bad_one_is_an_error() {
        assert_eq!(normalize_optional(None), Ok(None));
        assert_eq!(normalize_optional(Some("   ".into())), Ok(None));
        assert!(normalize_optional(Some("https://example.com".into())).is_err());
        assert!(
            normalize_optional(Some("meet.google.com/abc-defg-hij".into()))
                .unwrap()
                .is_some()
        );
    }

    #[test]
    fn the_link_is_stored_in_the_session_folder_and_goes_with_it() {
        let dir = std::env::temp_dir().join(format!("fung-meet-link-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        write_meet_source(
            &dir,
            "https://meet.google.com/abc-defg-hij",
            "abc-defg-hij",
            "t",
        )
        .unwrap();
        let stored: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.join(MEET_SOURCE_FILE)).unwrap()).unwrap();
        assert_eq!(stored["url"], "https://meet.google.com/abc-defg-hij");
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!dir.join(MEET_SOURCE_FILE).exists());
    }
}
