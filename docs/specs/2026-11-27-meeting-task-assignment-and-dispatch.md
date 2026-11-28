---
version: "0.2.0b"
created_at: "2026-11-27"
last_update: "2026-11-29"
status: "draft"
superseded_by: null
attributes:
  domain: "local-first-audio-ai"
  doc_type: "specification"
  scope: "FUNG Desktop — confirm and assign AI-proposed meeting action items, then send confirmed tasks to Zuri Mission Control, Jira, Trello or Notion through their APIs, or to a local file"
  language: "Thai-first"
---

# FUNG Desktop — ยืนยัน มอบหมาย และส่งงานจากการประชุม

## 1. Classification

| Field | Value |
| --- | --- |
| Complexity | C-3 — Documentation-Driven Implementation, หลาย phase |
| Risk | HIGH — FUNG เขียนข้อมูลเข้าระบบภายนอกเป็นครั้งแรก, เก็บ credential ของปลายทาง, เนื้อหางานจากการประชุมออกไป internet |
| Parent architecture | `docs/Desktop/ARCHITECTURE.md` |
| Parent feature designs | [`2026-08-11-live-meeting-external-retrieval-design.md`](2026-08-11-live-meeting-external-retrieval-design.md) (connector trust layer, preview hash, audit) · [`../plans/2026-09-30-meeting-task-manager-local-adapter.md`](../plans/2026-09-30-meeting-task-manager-local-adapter.md) (local API เดิมสำหรับ Mission Control; spec นี้ไม่ขยาย) |
| Amends | Non-goal "External writes" และ "vendor-specific connectors" ของ parent retrieval design — ดู §6.3 |
| Egress | ต้องเพิ่มรายการใน `docs/appendices/E-egress-register.md` ก่อน release (§9) |
| Approval state | Draft — รอเจ้าของอนุมัติ spec และตอบ open questions §11 |

## 2. ปัญหา

ผู้ใช้คาดว่า FUNG ทำงานต่อจากสรุปประชุม (Minute of Note) ได้ครบวง คือแตก task, มอบหมายคน
แล้วส่งเข้าแอปจัดการงาน/ERP/Zuri ได้ แต่โค้ดปัจจุบัน (main `8676b1d`) มีแค่ครึ่งแรก:

| ส่วน | สถานะปัจจุบัน | หลักฐาน |
| --- | --- | --- |
| สรุป 3 มุม (`whole_story`, `timeline`, `decisions_actions`) | IMPLEMENTED | `meeting_intel::summarize_and_export`, แท็บ "สรุปและถาม" |
| Action item ที่ AI สกัด พร้อม `owner` ที่เดาได้และ evidence | IMPLEMENTED เป็น `ai_proposed` | `graph_build.rs::extraction_mutations` |
| กล่องงานที่ AI เสนอในหน้า Home | IMPLEMENTED, อ่านอย่างเดียว | `lib.rs::list_meeting_action_items`, `StudioHome.tsx` |
| ร่าง action จาก transcript ที่ตรวจแล้ว ให้ Mission Control ดึงไป | IMPLEMENTED, local API, ไม่มี UI ใน FUNG | `meeting_task_manager.rs` ("Tasks are created only in Mission Control") |
| ยืนยันงาน / แก้ / ระบุผู้รับผิดชอบ / กำหนดส่ง | **ไม่มี** | — |
| ส่งงานไประบบภายนอก | **ไม่มี**; connector รับเฉพาะ capability อ่าน และปฏิเสธชื่อที่มี `create/update/delete/write/send` | `external_mcp.rs::ConnectorCapability::from_advertised` |
| Connector UI | มี แต่ซ่อนหลัง `VITE_FUNG_EXTERNAL_MEETING_TOOLS=1` และ `FUNG_EXTERNAL_MEETING_TOOLS=1` | `ExternalMeetingToolsPanel.tsx` |

ไฟล์ `FUNG-Minute-of-Note-*.docx` และเอกสารแตกงานในโปรเจกต์ SmartGift สร้างนอกแอป
(`.tmp-transcript/...` ไม่อยู่ใน Git) จึงไม่ใช่หลักฐานว่าแอปเคยมีขั้นมอบหมาย/ส่งงาน

## 3. Decision (เสนอ)

เพิ่ม **งานที่ยืนยันแล้ว (confirmed task)** เป็นข้อมูลชั้นใหม่ในเครื่อง แยกจากข้อเสนอของ AI
แล้วให้ส่งงานที่ยืนยันแล้วออกได้ 3 ทาง โดยทุกทางเริ่มจากผู้ใช้กดเอง:

```mermaid
flowchart LR
  AI["action_item (ai_proposed)"] -->|ผู้ใช้ตรวจ แก้ มอบหมาย| T["meeting_tasks (confirmed)"]
  AI -->|ผู้ใช้ปฏิเสธ| R["rejected — ไม่ถูกเสนอซ้ำ"]
  T -->|preview + อนุมัติ · Zuri API| Z["Zuri Mission Control (internet)"]
  T -->|preview + อนุมัติ · API ของแต่ละระบบ| M["Jira / Trello / Notion"]
  T -->|ส่งออกไฟล์| F[".md / .csv / .docx"]
```

| Phase | สิ่งที่ส่ง | Network | ส่งแยกได้ |
| --- | --- | --- | --- |
| P1 ตรวจและมอบหมายในเครื่อง | — | ไม่มี | ได้ |
| P2 ส่งออกไฟล์ (รวม Minute of Note `.docx` ที่มีตารางงาน) | — | ไม่มี | ได้ หลัง P1 |
| P3 กลไกส่งงาน + adapter ตัวแรก: Zuri API | ฟิลด์งานที่ผู้ใช้เห็นใน preview | internet ไปโฮสต์ Zuri | ได้ หลัง P1 |
| P4 adapter เพิ่ม: Jira, Trello, Notion (ทีละตัว) | ฟิลด์งานที่ผู้ใช้เห็นใน preview | internet ไปโฮสต์ของแต่ละระบบ | ได้ หลัง P3 |

**ลำดับที่ตกลง (2026-11-28):** ผู้ใช้ยืนยันว่า "Suri" คือ Zuri และให้เริ่มที่ Zuri ก่อน ลำดับจึงเป็น P1 → P3 → P2 → P4
P4 ยังอยู่ใน spec แต่ยังไม่มีระบบ PM/ERP ตัวแรก จึงเลื่อนไปจนกว่าจะเลือกระบบได้
Zuri รันบนอีกเครื่อง และผู้ใช้เลือกให้ **FUNG เป็นฝ่ายส่งออก** (ตกลง 2026-11-28, §11 Q3)
ผู้ใช้กำหนดให้ **มอง Zuri เป็นระบบปลายทางแบบเดียวกับ Jira, Trello และ Notion** และเรียก API ของระบบนั้นตรงๆ
(ตกลง 2026-11-29) P3 จึงสร้างกลไกส่งงานกลาง (§7) พร้อม adapter ของ Zuri และ P4 เพิ่ม adapter ระบบอื่นบนกลไกเดียวกัน

### ทางเลือกที่ไม่เลือก

- **ส่ง action item ของ AI ออกไปตรงๆ โดยไม่ยืนยัน:** ขัดกับหลัก `ai_proposed` ต้องไม่ถูกนับเป็นความจริง
  และ owner ที่ AI เดามาจาก speaker label อาจผิดคน
- **Webhook ส่ง transcript ทั้งบท + summary แบบ Call.md:** เป็นการเผยแพร่เนื้อหาการประชุมทั้งหมด
  scorecard ตัดสินให้เลื่อนไว้ก่อน (`CALLMD_FUNG_SCORECARD_TH.md` แถว "Workflow webhooks")
- **ส่งงานผ่าน MCP `tasks.create` เป็นทางหลัก:** ปลายทางทุกตัวต้องมี MCP server ที่สร้างงานได้ ซึ่งไม่ใช่ทุกระบบมี
  และผู้ใช้ต้องตั้ง server เพิ่ม — ผู้ใช้เลือกเรียก API ของแต่ละระบบตรงแทน (2026-11-29); MCP connector เดิมยังอ่านอย่างเดียว
- **ให้ Zuri ดึงงานจาก FUNG (loopback feed ใน `meeting_task_manager.rs`):** ใช้ไม่ได้เพราะ Zuri อยู่อีกเครื่อง
  และ local API เดิมเป็น loopback only
- **เปิด local API ของ FUNG ให้เครื่องอื่นในวงแลนดึง:** ต้องเปิดพอร์ตรับ connection, เพิ่ม TLS และการจับคู่เครื่อง
  และข้อมูลประชุมจะเปิดอยู่บนเครือข่าย — ผู้ใช้ไม่เลือก (2026-11-28)
- **ให้ผู้ใช้ใส่ URL/HTTP request อะไรก็ได้ (generic webhook):** ปลายทางและฟิลด์ตรวจไม่ได้ล่วงหน้า
  เสี่ยงส่งข้อมูลผิดที่ — ใช้ adapter ที่กำหนดโฮสต์และ endpoint ตายตัวแทน

## 4. P1 — ตรวจ แก้ และมอบหมายในเครื่อง

### 4.1 พฤติกรรม

- ทุก action item ที่ยังเป็น `ai_proposed` แสดงในส่วน **"งานจากการประชุม"** ของแท็บ "สรุปและถาม"
  และในกล่องงานหน้า Home (กล่องเดิมเพิ่มปุ่ม "ตรวจและมอบหมาย")
- ต่อรายการ ผู้ใช้ทำได้: แก้ชื่องาน, ใส่รายละเอียด, เลือกผู้รับผิดชอบ, ใส่วันกำหนดส่ง, เลือกความสำคัญ,
  **ยืนยัน** หรือ **ปฏิเสธ**; เพิ่มงานเองที่ AI ไม่ได้เสนอได้
- ช่องผู้รับผิดชอบเสนอชื่อจาก (1) speaker ที่ยืนยันตัวตนแล้วในโปรเจกต์ (2) ผู้รับผิดชอบที่เคยใช้ในโปรเจกต์
  และรับข้อความอิสระได้ ค่า `owner` ที่ AI เดาไว้แสดงเป็นคำแนะนำ ไม่กรอกให้อัตโนมัติ
- รายชื่อผู้รับผิดชอบมาจากข้อมูลในโปรเจกต์เท่านั้น ไม่ดึงรายชื่อผู้ใช้จาก Zuri หรือระบบปลายทาง
  (ตกลง 2026-11-28, §11 Q2) จึงไม่ต้องมี capability `directory.users.read`
- วันกำหนดส่ง: ถ้า transcript มีคำอย่าง "ภายในศุกร์นี้" ให้แสดงเป็นคำแนะนำพร้อม quote ไม่แปลงเป็นวันที่เอง
  (สอดคล้องกับ adapter เดิม "Date inference stays null")
- ทุกงานแสดงลิงก์กลับไปยังช่วงเสียง/segment ที่เป็นหลักฐาน
- ยืนยันหลายรายการพร้อมกันได้ แต่ต้องเห็นทุกรายการก่อนกด

### 4.2 ข้อมูล

ตารางใหม่ใน GenesisBlockDB ผ่าน schema path เดิม (`mobile.rs`):

| Table | Columns หลัก |
| --- | --- |
| `meeting_tasks` | `id`, `project_id`, `recording_id`, `source_node_id` (null ถ้าเพิ่มเอง), `title`, `description`, `assignee_label`, `assignee_ref` (null ได้), `due_date` (ISO date, null ได้), `priority` (`low`/`normal`/`high`), `status` (`confirmed`/`cancelled`), `evidence_segment_ids_json`, `revision`, `confirmed_by`, `confirmed_at`, `updated_at` |
| `meeting_task_dispatches` (ใช้ใน P3–P4) | `id`, `task_id`, `task_revision`, `target_kind` (`zuri`/`jira`/`trello`/`notion`/`file_export`), `destination_id`, `preview_hash`, `idempotency_key`, `status`, `external_ref`, `external_url`, `error_code`, `created_at`, `finished_at` |

- ยืนยันแล้ว: upsert edge `extracted_from` เดิมเป็น `confirmed` (transition ที่ `mobile.rs` อนุญาตอยู่แล้ว)
  และสร้างแถว `meeting_tasks`; ปฏิเสธ: เปลี่ยน edge เป็น `disputed` และไม่แสดงในกล่องงานอีก
- `id` ของงานกำหนดจาก `source_node_id` เพื่อให้กดยืนยันซ้ำไม่เกิดงานซ้อน; งานที่เพิ่มเองใช้ UUID
- แก้งานหลังยืนยันเพิ่ม `revision`; ประวัติการแก้เก็บใน audit event เดิม ไม่เก็บ transcript ซ้ำ
- งานที่ยืนยันแล้วไม่ถูกเขียนทับเมื่อสร้างสรุปใหม่ (rerun ได้ action item ใหม่เป็น `ai_proposed` แยกกัน)

## 5. P2 — ส่งออกไฟล์

- ปุ่ม "ส่งออกงาน" เลือกได้: Markdown (`.md`), CSV (`.csv` UTF-8 with BOM เพื่อให้ Excel อ่านภาษาไทยได้)
- **Minute of Note `.docx`:** เอกสารเดียวที่มีหัวประชุม, สรุป 3 มุม, ตารางมติ และตารางงานที่ยืนยันแล้ว
  (งาน / ผู้รับผิดชอบ / กำหนดส่ง / หลักฐาน) — เพิ่มเป็น local writer ถัดจาก `.md/.srt/.vtt` เดิม
- เขียนไฟล์ลงที่ที่ผู้ใช้เลือกผ่าน dialog เดิม ไม่มี network
- ส่งออกเฉพาะงานที่ยืนยันแล้ว; ข้อเสนอ AI ที่ยังไม่ตรวจไม่อยู่ในไฟล์ (Q5)

## 6. P3 — ส่งงานไปยังระบบปลายทางผ่าน API

### 6.1 แนวคิด: ปลายทางทุกตัวเป็น adapter แบบเดียวกัน

Zuri, Jira, Trello และ Notion เป็น **ปลายทางงาน (task destination)** แบบเดียวกัน
FUNG เรียก API ของแต่ละระบบโดยตรงจาก Rust ผ่าน adapter หนึ่งตัวต่อระบบ บนกลไกส่งงานกลางชุดเดียว (§7)
ฝั่ง Zuri ไม่ต้องตั้ง MCP server

แต่ละ adapter กำหนดตายตัว:

| ส่วน | ความหมาย |
| --- | --- |
| โฮสต์ที่อนุญาต | Zuri: โฮสต์จาก base URL ที่ผู้ใช้ลงทะเบียน · Jira Cloud: `<site>.atlassian.net` · Trello: `api.trello.com` · Notion: `api.notion.com` |
| Endpoint | สร้างงานได้อย่างเดียว + endpoint อ่านหนึ่งตัวสำหรับ "ทดสอบการเชื่อมต่อ" ไม่มี update/delete |
| Auth | token ที่ผู้ใช้สร้างเองในระบบปลายทาง (API token / integration token) ไม่มี OAuth ใน v1 |
| การ map ฟิลด์ | จาก payload มาตรฐาน §7.3 ไปเป็นฟิลด์ของระบบนั้น |
| ค่าตั้งต่อปลายทาง | ค่าที่ระบบบังคับ เช่น Jira project key + issue type, Trello list, Notion database — ผู้ใช้เลือกครั้งเดียวตอนลงทะเบียน |
| Idempotency | ส่ง `Idempotency-Key` ถ้าระบบรองรับ; ถ้าไม่รองรับใช้กฎ §7.2 ข้อ 4 |

### 6.2 Adapter ตัวแรก: Zuri

- Zuri อยู่บน internet (ตกลง 2026-11-29, §11 3b) base URL ต้องเป็น `https://` ที่ใช้ certificate จาก CA สาธารณะ
  FUNG ตรวจ certificate ตามปกติ ไม่มีตัวเลือกข้ามการตรวจ ไม่รับ self-signed และไม่รับ `http://`
- ไม่ใช้ proxy และไม่ตาม redirect ไปโฮสต์อื่น; ตั้ง timeout ต่อ call เพื่อไม่ให้ UI ค้างเมื่อ internet ช้า
- สิ่งที่ Zuri API ต้องมี (ฝั่ง Zuri นอก repo นี้; ยืนยันใน §11 Q7):
  - endpoint สร้างงานหนึ่งรายการ รับฟิลด์ตาม §7.3 และตอบ `id` + `url` ของงานที่สร้าง
  - token ที่สร้างงานได้อย่างเดียวและเพิกถอนได้ ไม่ใช่รหัสผ่านบัญชี
  - รับ header `Idempotency-Key` — ส่ง key เดิมซ้ำต้องได้งานเดิม ไม่สร้างงานใหม่
  - endpoint อ่านสำหรับทดสอบ token (เช่นข้อมูล workspace)
- ผลที่ Zuri ตอบบันทึกใน `meeting_task_dispatches` และแสดง "ส่งเข้า Zuri แล้ว"
- local API เดิมใน `meeting_task_manager.rs` ไม่เปลี่ยน และยังเป็น loopback only

### 6.3 การแก้ parent design

Parent retrieval design มี non-goal "External writes" และไม่รับ connector เฉพาะยี่ห้อ
spec นี้เสนอยกเว้นแบบจำกัด: **สร้างงานได้อย่างเดียว ผ่าน adapter ที่อยู่ในรายการ §6.1 เท่านั้น**
โดยใช้หลักเดียวกับ trust layer เดิม: default deny, grant ต่อโปรเจกต์พร้อมวันหมดอายุ, preview hash, อนุมัติ, audit
MCP connector เดิม (`external_mcp.rs`) ไม่เปลี่ยน ยังอ่านอย่างเดียว และยังปฏิเสธ capability ที่เขียนได้
โค้ดใหม่อยู่ใน module แยก (เสนอชื่อ `task_dispatch.rs`) ไม่ผ่าน MCP

## 7. กลไกส่งงาน (ใช้ใน P3 และ P4)

P4 เพิ่ม adapter ของ Jira, Trello และ Notion โดยไม่ต้องเปลี่ยนกลไกนี้

### 7.2 พฤติกรรม

1. ผู้ใช้เลือกงานที่ยืนยันแล้ว (1 ถึง 20 รายการ) → "ส่งไปยัง…" → เลือกปลายทางที่ลงทะเบียนและมี grant ของโปรเจกต์นี้
2. FUNG สร้าง preview แสดง **ทุกฟิลด์ที่จะออกจากเครื่อง** ต่อรายการ ตามรูปที่ adapter จะส่งจริง, ชื่อปลายทาง, โฮสต์, วันหมดอายุ
3. ผู้ใช้อนุมัติ preview นั้นครั้งเดียว; hash ผูกชุดงาน + `task_revision` + ฟิลด์ + ปลายทาง + ค่าตั้งของปลายทาง —
   แก้งานหลัง preview = preview ใช้ไม่ได้
4. Rust ส่งทีละรายการ พร้อม `idempotency_key = sha256(task_id, task_revision, destination_id)`:
   - บันทึกแถว dispatch เป็น `sending` ก่อนเรียก API; รายการที่สำเร็จแล้วไม่ถูกส่งซ้ำแม้กดใหม่
   - ปลายทางที่รับ `Idempotency-Key` (Zuri): ส่งซ้ำอัตโนมัติได้เมื่อ network ล้ม
   - ปลายทางที่ไม่รับ: ถ้าส่งไปแล้วแต่ไม่รู้ผล (timeout หลังส่ง) สถานะเป็น `unknown`
     ไม่ส่งซ้ำอัตโนมัติ และ UI ให้ผู้ใช้ตรวจในระบบปลายทางก่อนกด "ส่งอีกครั้ง"
5. ผลแต่ละรายการบันทึกใน `meeting_task_dispatches` (สำเร็จพร้อม `external_ref`/`external_url` หรือ error code)
   และแสดงทีละรายการ ไม่ rollback รายการที่สำเร็จแล้ว

### 7.3 Payload มาตรฐาน

| Field | ที่มา | หมายเหตุ |
| --- | --- | --- |
| `title` | `meeting_tasks.title` | บังคับ, ≤ 200 ตัวอักษร |
| `description` | `meeting_tasks.description` | ผู้ใช้เลือกได้ว่าจะแนบ quote หลักฐาน (สูงสุด 3 ช่วง, ≤ 500 ตัวอักษรรวม) หรือไม่ ค่าเริ่มต้นคือไม่แนบ |
| `assignee` | `assignee_label` | เป็นข้อความชื่อ (§11 Q2 ไม่ดึงรายชื่อผู้ใช้ปลายทาง); adapter ใส่ในฟิลด์ข้อความที่ระบบรับ หรือต่อท้าย description |
| `dueDate` | `due_date` | ISO date หรือไม่ส่ง |
| `priority` | `priority` | |
| `sourceLabel` | ชื่อโปรเจกต์ + ชื่อการประชุม + วันที่ | ไม่มี URL เข้าเครื่องผู้ใช้ |
| `idempotencyKey` | ตาม §7.2 ข้อ 4 | |

ไม่มี transcript ทั้งบท, ไฟล์เสียง, ชื่อ speaker อื่น, deep link หรือ path ในเครื่องใน payload
ฟิลด์ที่ระบบปลายทางบังคับ (เช่น Jira project key) มาจากค่าตั้งของปลายทางที่ผู้ใช้เลือกไว้ (§6.1)
และแสดงใน preview — FUNG ไม่เติมค่าจากข้อมูลประชุมเอง

### 7.4 Flag

เพิ่ม `FUNG_TASK_DISPATCH=1` + `VITE_FUNG_TASK_DISPATCH=1` แยกจาก flag ของ MCP connector เดิม
และเปิด adapter ทีละตัวจนกว่าจะผ่าน UAT กับระบบจริง

## 8. UX (ร่าง)

- ส่วน "งานจากการประชุม" ในแท็บ "สรุปและถาม": รายการ ข้อเสนอ AI (ป้าย "AI เสนอ") แยกจาก "ยืนยันแล้ว"
- แต่ละงานที่ยืนยันแล้วแสดงสถานะส่ง: "ยังไม่ส่ง", "ส่งเข้า Zuri แล้ว", "ส่งไป <ปลายทาง> แล้ว · เปิดดู", "ไม่แน่ใจว่าส่งถึงไหม · ตรวจก่อนส่งอีกครั้ง", "ส่งไม่สำเร็จ · ลองใหม่"
- Settings มีหน้า "ปลายทางงาน": เพิ่ม/ทดสอบ/ลบปลายทาง, ใส่ token, เลือกค่าตั้งที่ระบบบังคับ
- Preview sheet ของ P3/P4 แสดงฟิลด์ที่ออกจากเครื่องเป็นตาราง (ใช้รูปแบบเดียวกับ `ExternalMeetingToolsPanel`)
- ข้อความ error ภาษาไทยแยกตามสาเหตุ: ปลายทางไม่ตอบ, token ใช้ไม่ได้, ไม่มีสิทธิ์, grant หมดอายุ, ข้อมูลไม่ครบ, ปลายทางปฏิเสธ, ถูกจำกัดอัตรา (rate limit)
- Accessibility: ทุกปุ่มใช้คีย์บอร์ดได้, focus มองเห็นได้, สถานะใช้ข้อความ + สี, preview sheet คืน focus ให้ปุ่มที่เปิด

## 9. Privacy และ security invariants

- P1 และ P2 ไม่มี network call ใหม่
- ไม่มีอะไรออกจากเครื่องโดยไม่มีการกดของผู้ใช้; ไม่มีการส่งอัตโนมัติหลังประชุม
- ข้อเสนอ AI ที่ยังไม่ยืนยันไม่ถูกส่งออกผ่านทางใดเลย
- React ไม่เปิด connection ไปยังปลายทางและไม่เห็น token (เหมือน parent design)
- Token ของปลายทางอยู่ใน OS keyring ใต้ prefix ใหม่ `task-destinations/`
- Audit ทุกครั้ง: preview, อนุมัติ, ปฏิเสธ, ผลส่งแต่ละรายการ — เก็บ hash ไม่เก็บ payload ดิบ
- FUNG ไม่เปิดพอร์ตรับ connection ใหม่; การส่งงานทุกทางเป็น outbound ที่ผู้ใช้อนุมัติ
- เรียกได้เฉพาะโฮสต์และ endpoint ที่ adapter กำหนด ผ่าน `https://` เท่านั้น
- เพิ่มรายการใน egress register §1.11 ต่อ adapter (โฮสต์, ฟิลด์ที่ส่ง, ตัวกระตุ้น) ก่อน merge adapter นั้น
  ระบุว่าเป็นการส่งข้อมูลงานออกไป internet

## 10. Scope

### In scope

- P1–P4 ตาม §4–§7, ตารางใหม่สองตาราง, egress register และ traceability (`docs/appendices/D-traceability.md`)
- Requirement IDs ที่เสนอ (ยืนยันเลขตอนอนุมัติ):
  FR-118 ตรวจ/ยืนยัน/ปฏิเสธข้อเสนอ AI · FR-119 มอบหมายผู้รับผิดชอบและกำหนดส่ง ·
  FR-120 ส่งออกไฟล์งาน + Minute of Note `.docx` · FR-121 กลไกส่งงานแบบ preview + อนุมัติ และ adapter Zuri ·
  FR-122 adapter Jira, Trello, Notion · FR-123 สถานะการส่งต่องานและกันส่งซ้ำ

### Out of scope

- ดึงสถานะกลับจากระบบปลายทาง (งานเสร็จแล้วใน Jira แล้วสะท้อนกลับ FUNG) — v2
- แก้หรือลบงานในระบบปลายทางจาก FUNG
- Webhook / ส่ง transcript ทั้งบท
- ปลายทางนอกรายการ §6.1 และ generic webhook
- OAuth sign-in กับระบบปลายทาง (v1 ใช้ token ที่ผู้ใช้สร้างเอง)
- เขียนงานผ่าน MCP (`tasks.create`) — MCP connector ยังอ่านอย่างเดียว
- การยืนยันตัวตน speaker อัตโนมัติเพื่อเติมผู้รับผิดชอบ (อยู่ใน speaker-identification spec)
- การเพิ่ม API ฝั่ง Zuri (อยู่นอก repo นี้; spec นี้กำหนดแค่สิ่งที่ FUNG ต้องการใน §6.2)
- เปิด local API ของ FUNG ให้เครื่องอื่นเข้าถึง

## 11. Open questions (ต้องตอบก่อนอนุมัติ)

1. ~~**ปลายทางแรกคืออะไร**~~ **ตอบแล้ว 2026-11-28:** "Suri" คือ Zuri Mission Control และเริ่มที่ Zuri ก่อน
   P4 คือ Jira, Trello และ Notion; ลำดับในข้อ 8
2. ~~**รายชื่อผู้รับผิดชอบ**~~ **ตอบแล้ว 2026-11-28:** ใช้ชื่อในโปรเจกต์เท่านั้น (speaker ที่ยืนยันแล้วและชื่อที่เคยใช้)
   ไม่ดึงรายชื่อจาก Zuri หรือระบบปลายทาง และไม่เพิ่ม `directory.users.read`
3. ~~**Zuri ดึงหรือ FUNG ส่ง**~~ **ตอบแล้ว 2026-11-28:** Zuri อยู่อีกเครื่อง และให้ FUNG เป็นฝ่ายส่งออก (§6)
   - ~~3a~~ **แทนที่แล้ว 2026-11-29:** เดิมตอบว่า Zuri เพิ่ม MCP server ได้ แต่ผู้ใช้เลือกให้เรียก Zuri API ตรงเหมือนระบบอื่น (ดูข้อ 7)
   - ~~3b~~ **ตอบแล้ว 2026-11-29:** Zuri อยู่บน internet — ใช้ certificate จาก CA สาธารณะ และลง egress register เป็น internet egress (§6, §9)
4. **ส่งหลายรายการด้วยการอนุมัติครั้งเดียว:** parent design บังคับอนุมัติต่อ call; §7.2 เสนอให้หนึ่ง preview ครอบชุด
   (≤ 20 รายการ, hash ผูกทั้งชุด) — รับได้หรือต้องอนุมัติทีละรายการ
   (parent design เดิมใช้กับ MCP; กลไกใหม่ใน §7 ยังต้องตัดสินเรื่องนี้)
5. **`.docx`:** ต้องการ Minute of Note เป็น `.docx` จริงหรือ `.md` พอ และควรใส่ข้อเสนอ AI ที่ยังไม่ตรวจไหม
6. ~~**ลำดับ phase**~~ **ตอบแล้ว 2026-11-28 (ตามข้อ 1):** P1 → P3 → P2 → P4
7. **Zuri API:** Zuri มีหรือเพิ่ม endpoint สร้างงาน, token ที่สร้างงานได้อย่างเดียว และรับ `Idempotency-Key` ตาม §6.2 ได้ไหม
8. **ลำดับ adapter ใน P4:** Jira, Trello หรือ Notion ตัวไหนก่อน และใช้ Jira Cloud หรือ Jira ที่ติดตั้งเอง (Data Center)

## 12. Acceptance criteria

P1
- Action item ที่ AI เสนอ ยืนยันแล้วกลายเป็นแถว `meeting_tasks` และ edge เป็น `confirmed`; ปฏิเสธแล้ว edge เป็น `disputed` และไม่กลับมาในกล่องงาน
- กดยืนยันข้อเสนอเดิมซ้ำไม่สร้างงานซ้อน; สร้างสรุปใหม่ไม่เขียนทับงานที่ยืนยันแล้ว
- ระหว่างใช้ P1 ไม่มี network connection ใหม่ (ตรวจด้วย test ที่ไม่มี transport หรือ packet capture ใน UAT)

P2
- ไฟล์ `.csv` เปิดใน Excel แล้วภาษาไทยถูกต้อง; `.docx` มีตารางงานครบทุกงานที่ยืนยันแล้ว และไม่มีข้อเสนอที่ยังไม่ตรวจ

P3
- ส่งงานไป Zuri จำลอง (HTTPS server ใน test) ได้ request ตาม adapter ทุกฟิลด์ และไม่มีฟิลด์อื่น
- เรียกโฮสต์หรือ endpoint นอกที่ adapter กำหนด → ถูกปฏิเสธก่อนออกจากเครื่อง
- URL `http://` ถูกปฏิเสธ; certificate ผิด, หมดอายุ หรือ self-signed ถูกปฏิเสธ; redirect ไปโฮสต์อื่นถูกปฏิเสธ
- Zuri ไม่ตอบภายใน timeout → แสดงข้อความภาษาไทย และส่งซ้ำด้วย `Idempotency-Key` เดิม ไม่เกิดงานซ้ำ
- แก้งานหลังสร้าง preview แล้วกดส่ง → ถูกปฏิเสธด้วย preview mismatch
- ส่งซ้ำด้วยงาน/revision เดิม → ไม่เกิด call ใหม่; Zuri ล้มกลางชุด → รายการที่สำเร็จคงสถานะสำเร็จ
- ส่งสำเร็จแล้ว FUNG แสดง "ส่งเข้า Zuri แล้ว" พร้อมลิงก์งาน
- MCP connector เดิมยังปฏิเสธ capability เขียน (test `contract_rejects_unapproved_or_write_capabilities` ยังผ่านโดยไม่แก้)
- ไม่มี listener ใหม่ที่รับ connection จากนอกเครื่อง; local API เดิมยังเป็น loopback only
- ค้นใน log/audit/DB แล้วไม่พบ token หรือ payload ดิบ

P4 (ต่อ adapter)
- ส่งงานไประบบจำลองของ Jira / Trello / Notion ได้ request ตรงตาม API ของระบบนั้น
- ส่งไปแล้วไม่รู้ผล → สถานะ `unknown` ไม่ส่งซ้ำอัตโนมัติ
- rate limit จากปลายทาง → หยุดชุดที่เหลือ แสดงข้อความ และส่งต่อได้ภายหลังโดยไม่ซ้ำ
- ทุกข้อของ P3 ที่ไม่เกี่ยวกับ `Idempotency-Key` ผ่าน
- UAT กับบัญชีจริงของระบบนั้นก่อนเปิด adapter

ทุก phase
- `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --lib`, frontend tests, `npm run design-system:check` และ `git diff --check` ผ่าน
- UAT บน installed build ต่อ phase ก่อนปิด flag

## Version Diff

| Version | Change |
| --- | --- |
| 0.1.0b | First draft: confirmed-task layer, file export, Mission Control feed and a single `tasks.create` connector capability. |
| 0.1.1b | Recorded owner answers: "Suri" is Zuri and Zuri comes first; phase order is now P1 → P3 → P2 → P4, and P4 waits for a PM/ERP choice. |
| 0.1.2b | Recorded owner answer: assignees come from project names only; no remote user directory. |
| 0.1.3b | Zuri runs on another machine, so P3 is now an outbound `tasks.create` push to a Zuri MCP server over HTTPS. The loopback pull feed is dropped, and P4 reuses the same mechanism. |
| 0.1.4b | Recorded owner answer to 3a: Zuri can expose an HTTPS MCP server with `tasks.create`. |
| 0.1.5b | Zuri is on the internet: require a public-CA certificate, no proxy or cross-host redirects, a per-call timeout and a revocable task-only token; egress register marks it as internet egress. |
| 0.2.0b | Zuri is treated like Jira, Trello and Notion: FUNG calls each system's API through a fixed-host, create-only adapter on one dispatch path. MCP `tasks.create` is dropped and MCP connectors stay read-only. Adds unknown-outcome handling for APIs without idempotency keys, Q7 (Zuri API) and Q8 (P4 order). |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
|---|---|---|---|---|---|
| 0.1.0b | 2026-11-27 | draft | Proposed task review/assignment and three dispatch paths after the user found no assign/send step in the current build; awaiting owner approval. | d1a1c26 | Claude |
| 0.1.1b | 2026-11-28 | draft | Owner answered Q1 and Q6: Zuri first, phases P1 → P3 → P2 → P4. Q2–Q5 still open. | 568539c | Claude |
| 0.1.2b | 2026-11-28 | draft | Owner answered Q2: assignees from project names only. Q3–Q5 still open. | ae765c3 | Claude |
| 0.1.3b | 2026-11-28 | draft | Owner answered Q3: Zuri is on another machine and FUNG sends out. P3 redesigned as an outbound push; new sub-questions 3a and 3b. | 5b7dd1b | Claude |
| 0.1.4b | 2026-11-29 | draft | Owner answered 3a: Zuri can expose an MCP server with `tasks.create`. 3b, Q4 and Q5 still open. | 64c0de6 | Claude |
| 0.1.5b | 2026-11-29 | draft | Owner answered 3b: Zuri is on the internet. Q4 and Q5 still open. | cd5aab2 | Claude |
| 0.2.0b | 2026-11-29 | draft | Owner chose direct API adapters (Zuri like Jira/Trello/Notion) instead of MCP writes. Q4, Q5, Q7 and Q8 open. | pending | Claude |
