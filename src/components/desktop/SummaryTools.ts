// Template choice and document export for one recording's recap.
// Plain `createElement` rather than TSX: RecordingReview's test loads it
// through Node's type stripping, which does not read JSX.
// Spec: docs/specs/2027-01-01-summary-templates-and-document-export.md
import { createElement as h, useEffect, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import {
  exportMeetingDocx,
  generateMeetingSummary,
  getSummaryTemplate,
  meetingDocument,
  setSummaryTemplate,
} from "../../tauri.ts";
import {
  MAX_CUSTOM_CHARS,
  SUMMARY_TEMPLATES,
  exportFailureMessage,
  type MeetingDocument,
} from "../../lib/summaryTemplates.ts";

type Props = {
  projectId: string;
  recordingId: string;
  /** Adds the "summarise again" button where the panel has none of its own. */
  canRegenerate?: boolean;
};

export function PrintDocument({ document }: { document: MeetingDocument }) {
  return h(
    "div",
    { className: "summary-print" },
    h("h1", null, document.title),
    h("p", null, `ส่งออกเมื่อ ${document.exportedAt}`),
    ...document.sections.map((section) =>
      h(
        "section",
        { key: section.heading },
        h("h2", null, section.heading),
        ...section.paragraphs.map((text, index) => h("p", { key: index }, text)),
        section.bullets.length > 0
          ? h("ul", null, ...section.bullets.map((text, index) => h("li", { key: index }, text)))
          : null,
      ),
    ),
    document.transcript.length > 0
      ? h(
          "section",
          null,
          h("h2", null, "Transcript ฉบับเต็ม"),
          ...document.transcript.map((line, index) =>
            h("p", { key: index }, h("strong", null, `${line.time} ${line.speaker}: `), line.text),
          ),
        )
      : null,
  );
}

export function SummaryTools({ projectId, recordingId, canRegenerate }: Props): ReactNode {
  const [template, setTemplate] = useState("general");
  const [instructions, setInstructions] = useState("");
  const [notice, setNotice] = useState("");
  const [busy, setBusy] = useState(false);
  const [printing, setPrinting] = useState<MeetingDocument | null>(null);

  useEffect(() => {
    let current = true;
    setTemplate("general");
    setInstructions("");
    setNotice("");
    setPrinting(null);
    void getSummaryTemplate(projectId, recordingId)
      .then((saved) => {
        if (!current) return;
        setTemplate(saved.template);
        setInstructions(saved.instructions);
      })
      .catch(() => undefined);
    return () => {
      current = false;
    };
  }, [projectId, recordingId]);

  // Print only after the print view is on the page.
  useEffect(() => {
    if (!printing) return;
    const done = () => setPrinting(null);
    window.addEventListener("afterprint", done, { once: true });
    window.print();
    return () => window.removeEventListener("afterprint", done);
  }, [printing]);

  const attempt = async (action: () => Promise<string>) => {
    setBusy(true);
    setNotice("");
    try {
      setNotice(await action());
    } catch (error) {
      setNotice(exportFailureMessage(error));
    } finally {
      setBusy(false);
    }
  };

  const save = (next: string, text: string) => {
    // An empty custom box is not a choice yet; keep what was saved.
    if (next === "custom" && text.trim() === "") return Promise.resolve();
    return setSummaryTemplate(projectId, recordingId, next, text);
  };

  const button = (label: string, onClick: () => void) =>
    h("button", { type: "button", className: "summary-tools__button", disabled: busy, onClick }, label);

  return h(
    "div",
    { className: "summary-tools" },
    h(
      "label",
      { className: "summary-tools__field" },
      h("span", null, "แบบของสรุป"),
      h(
        "select",
        {
          value: template,
          disabled: busy,
          onChange: (event: { target: { value: string } }) => {
            const next = event.target.value;
            setTemplate(next);
            void attempt(async () => {
              await save(next, instructions);
              return "";
            });
          },
        },
        ...SUMMARY_TEMPLATES.map((item) => h("option", { key: item.id, value: item.id }, item.label)),
      ),
    ),
    template === "custom"
      ? h("textarea", {
          "aria-label": "สิ่งที่อยากให้สรุปเน้น",
          placeholder: "เช่น เน้นความเสี่ยงและเรื่องที่ยังไม่ได้ตัดสินใจ",
          maxLength: MAX_CUSTOM_CHARS,
          value: instructions,
          onChange: (event: { target: { value: string } }) => setInstructions(event.target.value),
          onBlur: () => {
            void attempt(async () => {
              await save("custom", instructions);
              return "";
            });
          },
        })
      : null,
    h(
      "div",
      { className: "summary-tools__actions" },
      canRegenerate
        ? button("สรุปใหม่ด้วยแบบนี้", () => {
            void attempt(async () => {
              if (template === "custom" && instructions.trim() === "") {
                return "พิมพ์สิ่งที่อยากให้เน้นก่อน";
              }
              await save(template, instructions);
              await generateMeetingSummary(projectId, recordingId);
              return "เข้าคิวสรุปแล้ว เปิดรายการนี้ใหม่เมื่องานเสร็จ";
            });
          })
        : null,
      button("ส่งออก Word", () => {
        void attempt(async () => {
          const result = await exportMeetingDocx(projectId, recordingId);
          return result ? `บันทึกแล้วที่ ${result.path}` : "";
        });
      }),
      button("พิมพ์ / บันทึก PDF", () => {
        void attempt(async () => {
          setPrinting(await meetingDocument(projectId, recordingId));
          return "";
        });
      }),
    ),
    notice ? h("p", { className: "summary-tools__notice", role: "status" }, notice) : null,
    printing && typeof window !== "undefined"
      ? createPortal(h(PrintDocument, { document: printing }), window.document.body)
      : null,
  );
}
