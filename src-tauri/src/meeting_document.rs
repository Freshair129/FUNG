//! One recording's recap and transcript as a document: the same content feeds
//! the DOCX file written here and the print view the frontend hands to the
//! system "Save as PDF".
//!
//! Spec: `docs/specs/2027-01-01-summary-templates-and-document-export.md`.

use crate::genesis_adapter as ga;
use crate::{meeting_intel, summary_templates};
use genesis_block_native::Storage;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Write};
use std::path::Path;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Section {
    pub(crate) heading: String,
    pub(crate) paragraphs: Vec<String>,
    pub(crate) bullets: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TranscriptLine {
    pub(crate) time: String,
    pub(crate) speaker: String,
    pub(crate) text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingDocument {
    pub(crate) title: String,
    pub(crate) exported_at: String,
    pub(crate) sections: Vec<Section>,
    pub(crate) transcript: Vec<TranscriptLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DocumentExportResult {
    pub(crate) path: String,
}

pub(crate) fn suggested_name(recording_id: &str) -> String {
    let short: String = recording_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect();
    format!("meeting-{short}.docx")
}

fn clock(ms: i64) -> String {
    format!(
        "{}:{:02}:{:02}",
        ms / 3_600_000,
        (ms / 60_000) % 60,
        (ms / 1000) % 60
    )
}

/// Turns one stored summary into a section. `whole_story` is prose; the other
/// two kinds are JSON lists. Content that does not parse is kept as text so an
/// export never silently loses it.
fn section(kind: &str, heading: &str, content: &str) -> Section {
    let mut section = Section {
        heading: heading.into(),
        paragraphs: Vec::new(),
        bullets: Vec::new(),
    };
    let field = match kind {
        "timeline" => "point",
        "decisions_actions" => "item",
        _ => {
            section.paragraphs = content
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect();
            return section;
        }
    };
    match serde_json::from_str::<Value>(content) {
        Ok(Value::Array(items)) => {
            section.bullets = items
                .iter()
                .filter_map(|item| {
                    let text = item.get(field)?.as_str()?.trim();
                    if text.is_empty() {
                        return None;
                    }
                    Some(match item.get("owner").and_then(Value::as_str) {
                        Some(owner) if !owner.trim().is_empty() => {
                            format!("{text} — {}", owner.trim())
                        }
                        _ => text.to_owned(),
                    })
                })
                .collect();
        }
        _ => section.paragraphs.push(content.trim().to_owned()),
    }
    section
}

/// The template recorded on the run that wrote a summary, or `general`.
fn template_of_run(storage: &Storage, summary_id: &str) -> Result<String, String> {
    let rows = ga::query_all(
        storage,
        "model_runs",
        &["parameters_json"],
        vec![ga::eq(
            "model_runs",
            "id",
            json!(format!("run:{summary_id}")),
        )],
    )?;
    let parameters = rows
        .first()
        .and_then(|row| row.get("model_runs.parameters_json"))
        .and_then(|value| match value {
            Value::String(raw) => serde_json::from_str::<Value>(raw).ok(),
            other => Some(other.clone()),
        });
    Ok(parameters
        .as_ref()
        .and_then(|value| value.get("template"))
        .and_then(Value::as_str)
        .unwrap_or(summary_templates::GENERAL)
        .to_owned())
}

pub(crate) fn build(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    exported_at: &str,
) -> Result<MeetingDocument, String> {
    let project = ga::query_all(
        storage,
        "projects",
        &["name"],
        vec![ga::eq("projects", "id", json!(project_id))],
    )?;
    let project_name = project
        .first()
        .and_then(|row| row.get("projects.name"))
        .and_then(Value::as_str)
        .ok_or("project not found")?
        .to_owned();

    let summaries = meeting_intel::summaries_for_recording(storage, project_id, recording_id)?;
    let mut sections = Vec::new();
    for (index, kind) in ["whole_story", "timeline", "decisions_actions"]
        .into_iter()
        .enumerate()
    {
        let Some(row) = summaries
            .rows
            .iter()
            .find(|row| row.kind == kind && !row.superseded)
        else {
            continue;
        };
        let template = template_of_run(
            storage,
            &meeting_intel::summary_row_id(project_id, recording_id, kind),
        )?;
        let heading = summary_templates::headings_for(&template)[index];
        sections.push(section(kind, heading, &row.content));
    }

    let transcript: Vec<TranscriptLine> =
        meeting_intel::transcript_lines(storage, project_id, recording_id)?
            .into_iter()
            .map(|(start_ms, speaker, text)| TranscriptLine {
                time: clock(start_ms),
                speaker,
                text,
            })
            .collect();

    if sections.is_empty() && transcript.is_empty() {
        return Err("nothing_to_export".into());
    }
    Ok(MeetingDocument {
        title: format!("บันทึกการประชุม — {project_name}"),
        exported_at: exported_at.to_owned(),
        sections,
        transcript,
    })
}

/// Escapes text for XML and drops the control characters XML 1.0 forbids.
fn xml(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' | '\n' | '\r' => out.push(' '),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}

/// One run. Word formats Thai with the complex-script properties, so font,
/// size and bold are each given twice.
fn run(text: &str, half_points: u32, bold: bool) -> String {
    let bold = if bold { "<w:b/><w:bCs/>" } else { "" };
    format!(
        "<w:r><w:rPr><w:rFonts w:ascii=\"Leelawadee UI\" w:hAnsi=\"Leelawadee UI\" w:cs=\"Leelawadee UI\"/>{bold}<w:sz w:val=\"{half_points}\"/><w:szCs w:val=\"{half_points}\"/><w:lang w:val=\"en-US\" w:bidi=\"th-TH\"/></w:rPr><w:t xml:space=\"preserve\">{}</w:t></w:r>",
        xml(text)
    )
}

fn paragraph(runs: &str, before: u32, indent: bool) -> String {
    let indent = if indent {
        "<w:ind w:left=\"360\" w:hanging=\"240\"/>"
    } else {
        ""
    };
    format!(
        "<w:p><w:pPr><w:spacing w:before=\"{before}\" w:after=\"80\"/>{indent}</w:pPr>{runs}</w:p>"
    )
}

fn document_xml(document: &MeetingDocument) -> String {
    let mut body = String::new();
    body.push_str(&paragraph(&run(&document.title, 32, true), 0, false));
    body.push_str(&paragraph(
        &run(&format!("ส่งออกเมื่อ {}", document.exported_at), 18, false),
        0,
        false,
    ));
    for section in &document.sections {
        body.push_str(&paragraph(&run(&section.heading, 26, true), 240, false));
        for text in &section.paragraphs {
            body.push_str(&paragraph(&run(text, 22, false), 0, false));
        }
        for text in &section.bullets {
            body.push_str(&paragraph(&run(&format!("• {text}"), 22, false), 0, true));
        }
    }
    if !document.transcript.is_empty() {
        body.push_str(&paragraph(&run("Transcript ฉบับเต็ม", 26, true), 240, false));
        for line in &document.transcript {
            let head = run(&format!("{} {}: ", line.time, line.speaker), 20, true);
            body.push_str(&paragraph(
                &format!("{head}{}", run(&line.text, 20, false)),
                0,
                false,
            ));
        }
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/><w:pgMar w:top=\"1134\" w:right=\"1134\" w:bottom=\"1134\" w:left=\"1134\" w:header=\"708\" w:footer=\"708\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>"
    )
}

const CONTENT_TYPES: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>";

const RELATIONSHIPS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>";

pub(crate) fn render_docx(document: &MeetingDocument) -> Result<Vec<u8>, String> {
    let failed = |error: &dyn std::fmt::Display| format!("export_render_failed: {error}");
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let document_part = document_xml(document);
    for (name, content) in [
        ("[Content_Types].xml", CONTENT_TYPES),
        ("_rels/.rels", RELATIONSHIPS),
        ("word/document.xml", document_part.as_str()),
    ] {
        archive
            .start_file(name, options)
            .map_err(|error| failed(&error))?;
        archive
            .write_all(content.as_bytes())
            .map_err(|error| failed(&error))?;
    }
    Ok(archive
        .finish()
        .map_err(|error| failed(&error))?
        .into_inner())
}

/// Writes the DOCX to the path the person chose and records it. The audit
/// keeps a hash, never the contents.
pub(crate) fn write_docx(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    bytes: &[u8],
    path: &Path,
    at: &str,
) -> Result<DocumentExportResult, String> {
    let is_docx = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("docx"));
    if !is_docx {
        return Err("export_wrong_extension".into());
    }
    std::fs::write(path, bytes).map_err(|error| format!("export_write_failed: {error}"))?;
    let path_text = path.display().to_string();
    ga::commit_rows(
        storage,
        vec![
            ga::upsert(
                "export_artifacts",
                // The contract enum has no docx kind; `txt` is what the other
                // document exports use.
                json!({"id": Uuid::new_v4().to_string(), "project_id": project_id, "kind": "txt", "file_path": path_text, "source_layer_id": null, "created_at": at}),
            ),
            ga::upsert(
                "audit_events",
                json!({
                    "id": Uuid::new_v4().to_string(),
                    "project_id": project_id,
                    "event_type": "meeting_document.exported",
                    "actor": "user",
                    "payload_json": {
                        "recordingId": recording_id,
                        "format": "docx",
                        "sha256": format!("{:x}", Sha256::digest(bytes)),
                    },
                    "created_at": at,
                }),
            ),
        ],
    )?;
    Ok(DocumentExportResult { path: path_text })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn document() -> MeetingDocument {
        MeetingDocument {
            title: "บันทึกการประชุม — A & B".into(),
            exported_at: "2027-01-01T00:00:00Z".into(),
            sections: vec![section(
                "decisions_actions",
                "มติ",
                r#"[{"item":"ส่ง <ใบเสนอราคา>","owner":"ฝ่ายขาย"},{"item":""}]"#,
            )],
            transcript: vec![TranscriptLine {
                time: clock(3_723_000),
                speaker: "ผู้พูด 1".into(),
                text: "สวัสดี\u{0}ครับ".into(),
            }],
        }
    }

    #[test]
    fn lists_become_bullets_and_unreadable_content_is_kept() {
        assert_eq!(document().sections[0].bullets, ["ส่ง <ใบเสนอราคา> — ฝ่ายขาย"]);
        assert_eq!(
            section("timeline", "h", "not json").paragraphs,
            ["not json"]
        );
        assert_eq!(
            section("whole_story", "h", "หนึ่ง\n\nสอง").paragraphs,
            ["หนึ่ง", "สอง"]
        );
    }

    #[test]
    fn docx_is_a_package_with_escaped_thai_text() {
        let bytes = render_docx(&document()).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        for name in ["[Content_Types].xml", "_rels/.rels"] {
            archive.by_name(name).unwrap();
        }
        let mut body = String::new();
        archive
            .by_name("word/document.xml")
            .unwrap()
            .read_to_string(&mut body)
            .unwrap();
        assert!(body.contains("A &amp; B"));
        assert!(body.contains("ส่ง &lt;ใบเสนอราคา&gt; — ฝ่ายขาย"));
        assert!(body.contains("สวัสดีครับ"));
        assert!(body.contains("1:02:03 ผู้พูด 1: "));
    }

    #[test]
    fn the_suggested_name_carries_no_path_characters() {
        assert_eq!(suggested_name("../ab-cd/efghij"), "meeting-abcdefgh.docx");
    }
}
