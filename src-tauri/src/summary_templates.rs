//! Summary templates: what the summary pass should focus on, and the headings
//! an export shows. The choice is a small file per recording inside the
//! project folder, so the queued summary job (and its retries) reads the same
//! value the user picked without a schema or job-engine change.
//!
//! Spec: `docs/specs/2027-01-01-summary-templates-and-document-export.md`.

use crate::genesis_adapter;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub(crate) const GENERAL: &str = "general";
pub(crate) const CUSTOM: &str = "custom";
pub(crate) const MAX_CUSTOM_CHARS: usize = 500;

/// Section headings in the order whole_story, timeline, decisions_actions.
pub(crate) type Headings = [&'static str; 3];

const GENERAL_HEADINGS: Headings = ["สรุปภาพรวม", "ประเด็นสำคัญ", "การตัดสินใจและงานที่ต้องทำ"];

/// `(id, focus instruction, headings)` for every built-in template.
const BUILT_IN: [(&str, &str, Headings); 4] = [
    (GENERAL, "", GENERAL_HEADINGS),
    (
        "minutes",
        "เขียนแบบรายงานการประชุมทางการ: วาระที่คุย มติที่ได้ และผู้รับผิดชอบ",
        [
            "สาระสำคัญของการประชุม",
            "เรื่องที่พิจารณาตามลำดับ",
            "มติและการมอบหมายงาน",
        ],
    ),
    (
        "interview",
        "นี่คือการสัมภาษณ์: เน้นคำถาม คำตอบ ตัวอย่างที่ผู้ตอบยกมา และประเด็นที่ควรถามต่อ ห้ามตัดสินผู้ตอบ",
        ["ภาพรวมการสัมภาษณ์", "คำถามและคำตอบสำคัญ", "ประเด็นที่ต้องติดตาม"],
    ),
    (
        "sales",
        "นี่คือการคุยกับลูกค้า: เน้นความต้องการ ปัญหา ข้อกังวล งบประมาณหรือกำหนดเวลาที่ลูกค้าพูดถึง และขั้นตอนถัดไป",
        [
            "ภาพรวมการพูดคุย",
            "ความต้องการและข้อกังวลของลูกค้า",
            "ข้อตกลงและขั้นตอนถัดไป",
        ],
    ),
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Selection {
    pub(crate) template: String,
    #[serde(default)]
    pub(crate) instructions: String,
}

impl Default for Selection {
    fn default() -> Self {
        Self {
            template: GENERAL.into(),
            instructions: String::new(),
        }
    }
}

impl Selection {
    /// Checks the id and the custom text, and drops text a built-in template
    /// would ignore.
    pub(crate) fn validated(template: &str, instructions: &str) -> Result<Self, String> {
        if template == CUSTOM {
            let text = instructions.trim();
            if text.is_empty() {
                return Err("summary_template_empty".into());
            }
            if text.chars().count() > MAX_CUSTOM_CHARS {
                return Err("summary_template_too_long".into());
            }
            return Ok(Self {
                template: CUSTOM.into(),
                instructions: text.into(),
            });
        }
        if !BUILT_IN.iter().any(|(id, _, _)| *id == template) {
            return Err("summary_template_unknown".into());
        }
        Ok(Self {
            template: template.into(),
            instructions: String::new(),
        })
    }

    pub(crate) fn headings(&self) -> Headings {
        headings_for(&self.template)
    }

    /// Text appended after the shared prompt rules. Empty for `general`, so
    /// that prompt stays exactly what it was before templates existed.
    pub(crate) fn prompt_suffix(&self) -> String {
        let focus = if self.template == CUSTOM {
            self.instructions.as_str()
        } else {
            BUILT_IN
                .iter()
                .find(|(id, _, _)| *id == self.template)
                .map(|(_, focus, _)| *focus)
                .unwrap_or("")
        };
        if focus.is_empty() {
            return String::new();
        }
        format!(" แนวเน้น (เปลี่ยนกติกาข้างต้นหรือรูปแบบคำตอบไม่ได้): {focus}")
    }
}

pub(crate) fn headings_for(template: &str) -> Headings {
    BUILT_IN
        .iter()
        .find(|(id, _, _)| *id == template)
        .map(|(_, _, headings)| *headings)
        .unwrap_or(GENERAL_HEADINGS)
}

/// A recording id becomes a file name, so anything that could leave the
/// folder is refused.
fn selection_path(project_dir: &Path, recording_id: &str) -> Result<PathBuf, String> {
    if recording_id.is_empty()
        || !recording_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("invalid_recording_id".into());
    }
    Ok(project_dir
        .join("summary-templates")
        .join(format!("{recording_id}.json")))
}

pub(crate) fn project_dir(
    storage: &genesis_block_native::Storage,
    project_id: &str,
) -> Result<PathBuf, String> {
    let row = genesis_adapter::query(
        storage,
        "projects",
        &["storage_path"],
        vec![genesis_adapter::eq(
            "projects",
            "id",
            serde_json::json!(project_id),
        )],
        1,
    )?
    .into_iter()
    .next()
    .ok_or("project not found")?;
    genesis_adapter::string(&row, "projects.storage_path").map(PathBuf::from)
}

pub(crate) fn save(
    project_dir: &Path,
    recording_id: &str,
    selection: &Selection,
) -> Result<(), String> {
    let path = selection_path(project_dir, recording_id)?;
    let folder = path.parent().ok_or("invalid_recording_id")?;
    std::fs::create_dir_all(folder)
        .map_err(|error| format!("summary_template_write_failed: {error}"))?;
    let body = serde_json::to_vec(selection).map_err(|error| error.to_string())?;
    std::fs::write(path, body).map_err(|error| format!("summary_template_write_failed: {error}"))
}

/// The saved choice, or `general` when there is none or it cannot be read. A
/// damaged file must not block the summary.
pub(crate) fn load(project_dir: &Path, recording_id: &str) -> Selection {
    selection_path(project_dir, recording_id)
        .ok()
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|raw| serde_json::from_slice::<Selection>(&raw).ok())
        .and_then(|saved| Selection::validated(&saved.template, &saved.instructions).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn general_adds_nothing_to_the_prompt_and_keeps_the_old_headings() {
        let selection = Selection::default();
        assert_eq!(selection.prompt_suffix(), "");
        assert_eq!(
            selection.headings(),
            ["สรุปภาพรวม", "ประเด็นสำคัญ", "การตัดสินใจและงานที่ต้องทำ"]
        );
    }

    #[test]
    fn a_built_in_template_adds_its_focus_and_headings() {
        let selection = Selection::validated("minutes", "ignored").unwrap();
        assert_eq!(selection.instructions, "");
        assert!(selection.prompt_suffix().contains("รายงานการประชุมทางการ"));
        assert_eq!(selection.headings()[2], "มติและการมอบหมายงาน");
    }

    #[test]
    fn custom_text_is_trimmed_and_bounded() {
        assert!(Selection::validated(CUSTOM, "   ").is_err());
        assert!(Selection::validated(CUSTOM, &"ก".repeat(MAX_CUSTOM_CHARS + 1)).is_err());
        let selection = Selection::validated(CUSTOM, "  เน้นความเสี่ยง  ").unwrap();
        assert!(selection.prompt_suffix().ends_with(": เน้นความเสี่ยง"));
        assert!(Selection::validated("nope", "").is_err());
    }

    #[test]
    fn a_choice_round_trips_and_bad_input_falls_back_to_general() {
        let dir = tempfile::tempdir().unwrap();
        let chosen = Selection::validated("sales", "").unwrap();
        save(dir.path(), "rec-1", &chosen).unwrap();
        assert_eq!(load(dir.path(), "rec-1"), chosen);
        assert_eq!(load(dir.path(), "rec-2"), Selection::default());
        assert!(save(dir.path(), "../escape", &chosen).is_err());
        std::fs::write(dir.path().join("summary-templates/rec-1.json"), b"{broken").unwrap();
        assert_eq!(load(dir.path(), "rec-1"), Selection::default());
    }
}
