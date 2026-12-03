---
version: "0.1.1b"
created_at: "2026-12-03"
last_update: "2026-12-03"
status: "beta"
superseded_by: null
attributes:
  domain: "transcript-export"
  doc_type: "plan"
  scope: "Plain-text and JSON transcript files produced by the existing export.render job"
  language: "Thai-first"
---

# Transcript export — TXT และ JSON

แผนนี้เพิ่มไฟล์ transcript แบบข้อความล้วน (`.txt`) และ JSON ให้ออกมาพร้อม SRT/VTT ใน job `export.render` เดิม
[`contracts/fung-cli-v1.yaml`](../../contracts/fung-cli-v1.yaml) และ [Product MCP roadmap](2026-10-20-product-mcp-feature-roadmap.md)
ระบุ kind `txt`/`json` ไว้แล้ว แต่ไม่ได้กำหนดรูปแบบไฟล์; แผนนี้กำหนดรูปแบบขั้นต่ำที่ deterministic.

## 1. ขอบเขต

- ทำใน `src-tauri/src/transcript_export.rs` เท่านั้น บวกข้อความ job event ใน `job_engine.rs`.
- ไม่มี schema ใหม่: `export_artifacts.kind` รับ `txt` และ `json` อยู่แล้ว (SQLite CHECK และ Genesis v8 เป็น Text).
- ไม่มี UI ใหม่: Review แสดง `artifact.kind.toUpperCase()` จึงแสดง `TXT`/`JSON` ได้เองโดยไม่ต้องมี label.
- Non-goals: ไม่ทำ command/CLI ใหม่, ไม่ export routed-endpoint recordings (เส้นทางนั้นยังไม่ export คำบรรยายเลย), ไม่เพิ่ม metadata ที่ระบบไม่มี.

## 2. แหล่งข้อมูลเดียวกับ SRT/VTT

ทั้งสี่รูปแบบใช้ cue list เดียวกันจาก `load_cues_named` แล้วผ่าน `prepare` เดียวกัน (ตัด segment ว่าง, เรียงตามเวลา, ขยาย cue ที่สั้นกว่า 40 ms)
ข้อความที่ผู้ใช้แก้แล้วอยู่ใน `transcript_segments.text` จึงตรงกันทุกไฟล์. ข้อความหลายบรรทัดถูกรวมเป็นบรรทัดเดียวด้วยช่องว่างเหมือน SRT/VTT;
การแทน `-->` ด้วย `→` และ escape `&<>` ยังเป็นเรื่องเฉพาะ SRT/VTT.

## 3. รูปแบบไฟล์

**TXT** — UTF-8, LF, ไม่มี BOM:

```text
โครงการ: <projects.name>
บันทึกเมื่อ: <recordings.created_at>

[hh:mm:ss] Speaker: text
[hh:mm:ss] text
```

- header ใส่เฉพาะค่าที่มีจริงและไม่ว่าง; recording ไม่มีคอลัมน์ title จึงใช้ชื่อโครงการและติดป้ายว่าโครงการ ไม่เรียกว่าชื่อการบันทึก.
- ชื่อโครงการที่ผู้ใช้พิมพ์เองถูกใส่ลง header ตามที่พิมพ์ (รวมบรรทัดเป็นบรรทัดเดียวเท่านั้น) ทั้งในไฟล์ anonymous และ `-named`;
  ระบบไม่กรองชื่อบุคคลออกจากข้อความที่ผู้ใช้ตั้งเอง. สิ่งที่รับประกันคือชื่อที่ยืนยันจาก voice identity ไม่ลงไฟล์ anonymous.
- เวลาเป็น start ของ cue ปัดลงเป็นวินาที; ชั่วโมงไม่ถูกตัดที่สองหลัก.
- ไม่มีผู้พูด (เช่น file import ก่อน diarization) ไม่มี `: ` ค้าง.

**JSON** — UTF-8, pretty-printed, ลงท้ายด้วย LF, key order คงที่ตาม struct:

```json
{ "version": 1, "recordingId": "…", "segments": [ { "startMs": 0, "endMs": 900, "speaker": "Speaker 1", "text": "…" } ] }
```

`speaker` เป็น `null` เมื่อไม่มี. `endMs` คือค่าหลัง `prepare` จึงตรงกับ SRT/VTT.

## 4. ชื่อไฟล์และ artifact

- ใช้ stem เดียวกับคำบรรยายเดิม: `exports/transcript-<recording id 8 ตัวแรก>.{srt,vtt,txt,json}`.
  (brief เสนอ `meeting-<id>`; ใช้ stem เดิมเพื่อให้สี่ไฟล์ของ run เดียวอยู่คู่กันและไม่ชนกับ `meeting-<id>.md` ของ summary)
- run ที่ผู้ใช้เลือก "ใช้ชื่อบุคคลที่ยืนยันแล้ว" ขณะปลดล็อกเขียน `transcript-<id8>-named.{srt,vtt,txt,json}` ตามกติกาเดิมของ named subtitles:
  ชื่อมาจาก `confirmed_names_for_job` เท่านั้น และไม่เคยเขียนลงไฟล์ไม่มี `-named`.
- เขียนทั้งสี่ไฟล์เป็น `<name>.tmp` ก่อน แล้ว rename เข้าที่หลังเขียนครบ; ถ้าเขียนหรือ rename ล้มเหลวจะลบ temp ทิ้งและไม่ commit แถว.
  แถว `export_artifacts` สี่แถว (`srt`, `vtt`, `txt`, `json`) commit ใน transaction เดียวหลัง rename สำเร็จทั้งหมด.
  ถ้า rename ล้มกลางทาง อาจมีไฟล์ใหม่ปนไฟล์เดิมใน path เดิม แต่ทุก path ที่แถวชี้ยังมีไฟล์อยู่.
- `id` ของแถวคงที่: `transcript-export:{project_id}:{stem}:{kind}` (แบบเดียวกับ `audio-export:` ใน `audio_export.rs`) การ retry จึง upsert แถวเดิม
  ไม่เพิ่มแถวใหม่ทุกครั้ง. แถวที่ run ก่อนหน้านี้สร้างด้วย UUID สุ่มยังค้างอยู่ ไม่ได้ migrate.
- `list_export_artifacts` อ่านทุก kind อยู่แล้ว ไฟล์ใหม่จึงอยู่ในรายการไฟล์ส่งออกของ Review.
- Follow-up (ไม่ได้แก้ในงานนี้): kind `txt` ถูกใช้กับไฟล์ Markdown ของ summary (`meeting_intel.rs`) และ CSV ของ task export (`task_export.rs`) ด้วย
  Review จึงอาจแสดงหลายแถวที่เป็น `TXT` แต่เป็นไฟล์คนละชนิด.

## 5. Tasks และการตรวจ

1. Renderer `to_txt`/`to_json` และ test: escaping, หลายบรรทัด, ภาษาไทย, transcript ว่าง, ลำดับ, ms→timestamp.
2. ต่อเข้า `render_subtitles_named` + artifact registration test.
3. Privacy test: anonymous txt/json ไม่มีชื่อที่ยืนยันแล้ว ขณะที่ `-named` มี.
4. ตรวจ: `cargo fmt --check`, `cargo clippy --lib --all-targets -D warnings`, `cargo test --lib`, `git diff --check`.

Exit gate: คำสั่งข้างบนผ่านบน worktree นี้. ไม่ได้อ้าง installed-app หรือ UI acceptance.

ผลการตรวจ 2026-12-03 (worktree `feat/transcript-text-json-export`, ยังไม่ commit):

- `cargo fmt --manifest-path src-tauri/Cargo.toml --all --check` — ผ่าน.
- `cargo clippy --manifest-path src-tauri/Cargo.toml --lib --all-targets -- -D warnings` — ผ่าน.
- `cargo test --manifest-path src-tauri/Cargo.toml --lib transcript_export` — 27 passed, 0 failed.
- `cargo test --manifest-path src-tauri/Cargo.toml --lib` — 1246 passed, 0 failed, 16 ignored; desktop_playback ไม่ fail จึงไม่ต้องรันซ้ำ.
- `git diff --check` — ผ่าน.
- รอบก่อนหน้า (ก่อนแก้ minors, แก้เฉพาะ comment ใน TS): `npx tsc --noEmit -p .`, `npm run build`, test:callmd-history 30/30, test:job-actions 30/30, test:ci-coverage 4/4 — ผ่าน; ไม่ได้รันซ้ำเพราะรอบนี้ไม่แตะ TS.

## 6. Review

Agent self-review 2026-12-03 (ไม่ใช่การอนุมัติจากเจ้าของหรือมนุษย์): ขอบเขตไม่แตะ schema/contract; ความเสี่ยงหลักคือชื่อบุคคลรั่วลงไฟล์ anonymous ซึ่งมี test ครอบ.
