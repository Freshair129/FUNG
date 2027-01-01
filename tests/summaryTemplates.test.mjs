import assert from "node:assert/strict";
import { test } from "node:test";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { PrintDocument, SummaryTools } from "../src/components/desktop/SummaryTools.ts";
import { SUMMARY_TEMPLATES, exportFailureMessage } from "../src/lib/summaryTemplates.ts";

test("the panel offers every template and both exports", () => {
  const markup = renderToStaticMarkup(createElement(SummaryTools, { projectId: "p", recordingId: "r", canRegenerate: true }));
  for (const template of SUMMARY_TEMPLATES) assert.ok(markup.includes(`value="${template.id}"`), template.id);
  assert.match(markup, /ส่งออก Word/);
  assert.match(markup, /บันทึก PDF/);
  assert.match(markup, /สรุปใหม่ด้วยแบบนี้/);
});

test("the print view shows the recap and transcript as text, never as markup", () => {
  const markup = renderToStaticMarkup(createElement(PrintDocument, {
    document: {
      title: "ประชุม",
      exportedAt: "2027-01-01",
      sections: [{ heading: "มติ", paragraphs: [], bullets: ["<script>x</script>"] }],
      transcript: [{ time: "0:00:01", speaker: "ผู้พูด 1", text: "สวัสดี" }],
    },
  }));
  assert.ok(!markup.includes("<script>"));
  assert.match(markup, /สวัสดี/);
});

test("export failures are explained without raw internals", () => {
  assert.match(exportFailureMessage("invalid input: nothing_to_export"), /ยังไม่มีสรุป/);
  assert.equal(exportFailureMessage(new Error("C:\\secret\\path")), "ทำรายการไม่สำเร็จ ลองใหม่อีกครั้ง");
});
