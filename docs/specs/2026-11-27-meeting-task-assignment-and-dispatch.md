---
version: "0.5.1"
created_at: "2026-11-27"
last_update: "2026-11-29"
status: "beta"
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
| Approval state | Approved by owner on 2026-11-29. §11 ข้อ 8 ตอบแล้ว 2026-11-29: P4 ทำ Trello และ Notion; Jira เลื่อนออกไป |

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
  T -->|ส่งออกไฟล์| F[".md / .csv"]
```

| Phase | สิ่งที่ส่ง | Network | ส่งแยกได้ |
| --- | --- | --- | --- |
| P1 ตรวจและมอบหมายในเครื่อง | — | ไม่มี | ได้ |
| P2 ส่งออกไฟล์ (รวม Minute of Note `.md` ที่มีตารางงาน) | — | ไม่มี | ได้ หลัง P1 |
| P3 กลไกส่งงาน + adapter ตัวแรก: Zuri API | ฟิลด์งานที่ผู้ใช้เห็นใน preview | internet ไปโฮสต์ Zuri | ได้ หลัง P1 |
| P4 adapter เพิ่ม: Jira, Trello, Notion (ทีละตัว) | ฟิลด์งานที่ผู้ใช้เห็นใน preview | internet ไปโฮสต์ของแต่ละระบบ | ได้ หลัง P3 |

**ลำดับที่ตกลง (2026-11-28):** ผู้ใช้ยืนยันว่า "Suri" คือ Zuri และให้เริ่มที่ Zuri ก่อน ลำดับจึงเป็น P1 → P3 → P2 → P4
P4 ยังอยู่ใน spec แต่ยังไม่มีระบบ PM/ERP ตัวแรก จึงเลื่อนไปจนกว่าจะเลือกระบบได้
(ตอบ 2026-11-29, §11 ข้อ 8: P4 ทำ Trello และ Notion ก่อน; Jira ยังไม่ทำ)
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
| `meeting_tasks` | `id`, `project_id`, `recording_id`, `source_node_id` (null ถ้าเพิ่มเอง), `title`, `description`, `assignee_label`, `assignee_ref` (null ได้), `due_date` (ISO date, null ได้), `priority` (`low`/`normal`/`high`), `status` (`confirmed`/`rejected`/`cancelled`), `evidence_segment_ids_json`, `revision`, `confirmed_by`, `confirmed_at`, `updated_at` |
| `meeting_task_dispatches` (ใช้ใน P3–P4) | `id`, `task_id`, `task_revision`, `target_kind` (`zuri`/`jira`/`trello`/`notion`/`file_export`), `destination_id`, `preview_hash`, `idempotency_key`, `status`, `external_ref`, `external_url`, `error_code`, `created_at`, `finished_at` |

- ยืนยันแล้ว: upsert edge `extracted_from` เดิมเป็น `confirmed` (transition ที่ `mobile.rs` อนุญาตอยู่แล้ว)
  และสร้างแถว `meeting_tasks`; ปฏิเสธ: เปลี่ยน edge เป็น `disputed` และบันทึกแถว `meeting_tasks` สถานะ `rejected`
  เพราะ extraction รอบใหม่เขียน edge เดิมกลับเป็น `ai_proposed`; รายการข้อเสนอจึงกรองด้วยแถว `meeting_tasks` ไม่ใช่สถานะ edge
- `id` ของงานกำหนดจาก `source_node_id` เพื่อให้กดยืนยันซ้ำไม่เกิดงานซ้อน; งานที่เพิ่มเองใช้ UUID
- แก้งานหลังยืนยันเพิ่ม `revision`; ประวัติการแก้เก็บใน audit event เดิม ไม่เก็บ transcript ซ้ำ
- งานที่ยืนยันแล้วไม่ถูกเขียนทับเมื่อสร้างสรุปใหม่ (rerun ได้ action item ใหม่เป็น `ai_proposed` แยกกัน)

## 5. P2 — ส่งออกไฟล์

- ปุ่ม "ส่งออกงาน" เลือกได้: Markdown (`.md`), CSV (`.csv` UTF-8 with BOM เพื่อให้ Excel อ่านภาษาไทยได้)
- **Minute of Note `.md`:** เอกสารเดียวที่มีหัวประชุม, สรุป 3 มุม, ตารางมติ และตารางงานที่ยืนยันแล้ว
  (งาน / ผู้รับผิดชอบ / กำหนดส่ง / หลักฐาน) — ต่อยอด writer `.md` เดิม ไม่เพิ่ม `.docx`
  (ตกลง 2026-11-29, §11 Q5)
- เขียนไฟล์ลงที่ที่ผู้ใช้เลือกผ่าน dialog เดิม ไม่มี network
- ส่งออกเฉพาะงานที่ยืนยันแล้ว; ข้อเสนอ AI ที่ยังไม่ตรวจไม่อยู่ในไฟล์

**สิ่งที่ตัดสินใจตอนทำ P2 (2026-11-29):**
- "สรุป 3 มุม" ใน Minute of Note ใช้ `whole_story` และ `timeline` ส่วนมุม `decisions_actions` ไม่ใส่ตรง ๆ
  เพราะรายการนั้นปนงานที่ AI เสนอแต่ยังไม่ตรวจ; มุมนี้แทนด้วยตารางมติ + ตารางงานที่ยืนยันแล้ว
- ตารางมติมาจาก node `decision` ของการประชุมใน graph ไม่รวมรายการที่ถูกปฏิเสธ (`disputed`);
  ในไฟล์มีป้ายว่าสรุปส่วนนี้สร้างโดย AI
- ไม่มี transcript ฉบับเต็มในไฟล์ หลักฐานแสดงเป็นช่วงเวลา (เช่น `0:01:01–0:01:05`) ไม่ใช่ข้อความ
- CSV: UTF-8 with BOM, บรรทัดแบบ CRLF, ทุกช่องอยู่ในเครื่องหมายคำพูด;
  ช่องที่ขึ้นต้นด้วย `= + - @` ถูกใส่ `'` นำหน้า เพื่อไม่ให้ Excel รันเป็นสูตร
- Markdown: escape อักขระ Markdown และ HTML ในข้อความทุกช่อง
- Rust เปิด save dialog และเขียนไฟล์เอง; บันทึก `export_artifacts` และ audit `meeting_tasks.exported`
  ที่เก็บ hash และจำนวนงาน ไม่เก็บเนื้อหาไฟล์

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
| Idempotency | ใช้กลไกกันซ้ำของระบบถ้ามี (Zuri: `trace.idempotencyKey`); ถ้าไม่มีใช้กฎ §7.2 ข้อ 4 |

### 6.2 Adapter ตัวแรก: Zuri (`meeting-action-intake.v1`)

Zuri มี contract รับงานจาก FUNG อยู่แล้ว (ตรวจในโค้ด zuri.ai 2026-11-29) FUNG ปรับตาม contract นี้ ไม่ออกแบบใหม่
เจ้าของ contract คือ Zuri (FR-069 / ADR-025 ฝั่ง zuri.ai); ถ้า Zuri เปลี่ยน `schemaVersion` adapter ต้องปรับตาม

อ้างอิงฝั่ง Zuri (repo `zuri.ai`, path ใต้ `apps/server/src/`):
`modules/project-manager/import/meeting-contracts.js` (`zMeetingActionIntake`),
`modules/project-manager/import/meeting-action-intake.js`,
`app/api/import/meeting-actions/{dry-run,commit}/route.js` และ `docs/appendices/A-api-spec.md` §Meeting identity binding and action intake

#### Endpoint

| Method | Path | ใช้ทำอะไร |
| --- | --- | --- |
| `POST` | `/api/import/meeting-actions/dry-run` | ตรวจและแสดงผลล่วงหน้า ไม่บันทึก |
| `POST` | `/api/import/meeting-actions/commit` | สร้าง WorkItem จริงใน transaction เดียว |

- Header: `Authorization: Bearer apik_…` — API key ระดับ tenant ที่ผู้ใช้สร้างใน Zuri
- Body: `{ "intake": <meeting-action-intake.v1>, "workspaceId"?: string, "projectId"?: string }` — FUNG ส่งแค่ `intake`

#### การ map จาก FUNG ไป `intake`

| ฟิลด์ใน contract | ที่มาใน FUNG | หมายเหตุ |
| --- | --- | --- |
| `schemaVersion` | ค่าคงที่ `meeting-action-intake.v1` | |
| `trace.correlationId` | UUID ใหม่ต่อการส่งหนึ่งครั้ง | ใช้ค้น log ทั้งสองฝั่ง |
| `trace.idempotencyKey` | `sha256(destination_id, recording_id, [task_id:task_revision เรียงลำดับ])` | งานหรือ revision เปลี่ยน = key ใหม่ |
| `source.app` | `FUNG` | |
| `source.userId` | id ผู้ใช้ FUNG ที่คงที่ต่อเครื่อง/บัญชี | ต้องผูกกับ Person ใน Zuri ก่อน (ดู "ตั้งค่าครั้งแรก") |
| `scope.workspaceCode` / `projectCode` / `workstreamCode` | ค่าตั้งของปลายทางต่อโปรเจกต์ FUNG | ผู้ใช้เลือกครั้งเดียว; `workstreamCode` ต้องมี `projectCode` |
| `meeting.meetingId`, `meeting.recordingId` | id การบันทึกใน FUNG | |
| `meeting.transcriptRevision` | revision ของ transcript ที่ใช้สร้างงาน | |
| `meeting.title` | ชื่อการประชุม | |
| `actions[].actionId` | `meeting_tasks.id` | คงที่ต่องาน |
| `actions[].title` / `description` | `title` / `description` | |
| `actions[].assignee` | `{ sourceUserId: <id ผู้รับผิดชอบในโปรเจกต์ FUNG>, displayName: assignee_label }` | Zuri resolve เป็น Person เอง; ถ้ายังไม่ผูก Zuri ตอบ warning `ASSIGNEE_*` และไม่มอบหมายเอง |
| `actions[].targetAt` | `due_date` | ISO date |
| `actions[].tags` | ไม่ส่งใน v1 | |
| `actions[].confidence` | ไม่ส่ง | งานผ่านการยืนยันของคนแล้ว ค่า confidence ของ AI ไม่เกี่ยว |
| `actions[].evidence` | ค่าเริ่มต้น: `{ type: "TIMESTAMP", ref: <segment id>, startMs, endMs }` | ไม่มี `quote` เว้นแต่ผู้ใช้เลือกแนบ (ข้อจำกัดเดียวกับ §7.3) |

- หนึ่งการส่ง = หนึ่งการประชุม, 1 ถึง 200 งาน (ขีดจำกัดของ contract)
- `priority` ไม่ส่งไป Zuri (contract v1 ไม่มีฟิลด์นี้ และเจ้าของยืนยันว่าไม่ต้องการ 2026-11-29)

#### ลำดับการส่ง

1. FUNG แสดง preview ทุกฟิลด์ของ `intake` ในเครื่อง ยังไม่มี network
2. ผู้ใช้กด "ตรวจกับ Zuri" → FUNG เรียก `dry-run`
3. FUNG แสดงผลจาก Zuri: workspace/project ที่จะลง, งานที่จะสร้าง และ `warnings` (เช่นผู้รับผิดชอบที่ยังไม่ผูก)
4. ผู้ใช้กด "ส่งเข้า Zuri" → FUNG เรียก `commit` ด้วย `intake` เดิมทุกไบต์ (hash ต้องตรงกับที่ dry-run)
5. Zuri บันทึกทั้งชุดใน transaction เดียว: สำเร็จทั้งชุดหรือไม่บันทึกเลย

#### กันส่งซ้ำ

- ส่ง key เดิมกับเนื้อหาเดิม → Zuri ตอบ `replay: true` พร้อมผลเดิม ไม่สร้างงานใหม่ FUNG ถือว่าสำเร็จ
- ส่ง key เดิมกับเนื้อหาต่าง → Zuri ปฏิเสธ (`idempotencyConflict`) FUNG บันทึกเป็น `unknown` (Zuri เคย commit key นี้แล้ว)
  ให้ผู้ใช้ตรวจใน Zuri ไม่ส่งซ้ำเอง
- network ล้มระหว่าง `commit` → FUNG บันทึกเป็น `unknown`; การส่งซ้ำใช้ key เดิมจึงไม่สร้างงานซ้ำ
  แต่ตอนนี้ Zuri จะตอบเป็น conflict แทน `replay: true` จนกว่าจะแก้ข้อบกพร่องฝั่ง Zuri (§7.2b)

#### ข้อผิดพลาดที่ต้องแสดงเป็นภาษาไทย

| HTTP / code | ความหมายต่อผู้ใช้ |
| --- | --- |
| `401 AUTH_REQUIRED` | API key ใช้ไม่ได้หรือถูกเพิกถอน |
| `403 MEETING_SOURCE_IDENTITY_NOT_LINKED` | ผู้ใช้ FUNG ยังไม่ถูกผูกกับคนใน Zuri |
| `403/404 MEETING_TARGET_NOT_AUTHORIZED`, `MEETING_TARGET_NOT_FOUND` | ไม่มีสิทธิ์หรือไม่พบ workspace |
| `400 MEETING_SCOPE_MISMATCH`, `MEETING_SCOPE_INVALID`, `404 MEETING_PROJECT_NOT_FOUND`, `MEETING_WORKSTREAM_NOT_FOUND` | ค่าตั้งปลายทางไม่ตรงกับข้อมูลใน Zuri |
| `400 MEETING_ACTION_CONTRACT_INVALID` | ข้อมูลไม่ตรง contract — เป็น bug ฝั่ง FUNG |
| `400 MEETING_MODE_UNSUPPORTED`, `403 MEETING_BUSINESS_SCOPE_REQUIRED` | workstream/workspace นี้รับงานจากการประชุมไม่ได้ |

#### ตั้งค่าครั้งแรก

1. ใน Zuri: สร้าง API key ระดับ tenant
   - **ความเสี่ยงที่ยอมรับ (2026-11-29):** key นี้ทำได้มากกว่าสร้างงาน ถ้าหลุดจะกระทบทั้ง tenant
   - ลดความเสี่ยงฝั่ง FUNG: เก็บใน OS keyring เท่านั้น, ใช้ได้แค่สอง endpoint ใน §6.2 บนโฮสต์ที่ลงทะเบียน,
     ไม่แสดงใน UI/log หลังบันทึก, และ Settings มีปุ่มลบ key; แนะนำให้สร้าง key แยกสำหรับ FUNG เพื่อเพิกถอนได้โดยไม่กระทบระบบอื่น
2. ใน Zuri: owner ผูก `source.userId` ของ FUNG (และ id ผู้รับผิดชอบที่ต้องการ) กับ Person ผ่าน `POST /api/identity/meeting-bindings`
3. ใน FUNG: เพิ่มปลายทาง Zuri ใส่ base URL และ API key แล้วเลือก workspace/project/workstream ต่อโปรเจกต์
4. FUNG ทดสอบการเชื่อมต่อด้วย `dry-run` ของงานทดสอบหลังผู้ใช้กดเอง (ไม่บันทึกอะไรใน Zuri)

#### รายละเอียดที่กำหนดตอนทำ P3 (2026-11-29)

- หนึ่งโปรเจกต์ FUNG มีปลายทาง Zuri ได้หนึ่งที่ (`task_destinations.id = zuri:<project_id>`); การลงทะเบียนปลายทางถือเป็น grant ของโปรเจกต์นั้น
  ยังไม่มีวันหมดอายุของ grant — ลบปลายทางได้จาก panel ซึ่งลบ API key ออกจาก keyring ด้วย
- `source.userId` สร้างครั้งแรกตอนลงทะเบียน (`fung-<uuid>`) และแสดงใน panel ให้ owner ของ Zuri นำไปผูกกับ Person
- `assignee.sourceUserId` = `fung-name:<ชื่อตัวพิมพ์เล็ก>` เพราะ §11 Q2 ใช้ชื่อในโปรเจกต์ ไม่มี id ผู้ใช้; ถ้ายังไม่ผูก Zuri ขึ้น warning
- `meeting.transcriptRevision` = hash ของ id + `updated_at` ของ transcript segments ในบันทึก (`fung-seg-…`)
- `trace.correlationId` = `trace.idempotencyKey` เพื่อให้ `dry-run` และ `commit` ส่ง byte เดียวกันได้
- งานที่ส่งสำเร็จแล้วไม่ถูกรวมในชุดถัดไป (แก้งานหลังส่งจะไม่ส่งซ้ำ เพราะ v1 ไม่มีการแก้งานในปลายทาง)
- error body ของ Zuri มีแค่ข้อความ FUNG จึงแยกกรณีจาก HTTP status + ข้อความ; `external_ref` = `executionRunId` ของ Zuri (ไม่มี URL ต่องาน)
- ตั้งค่าปลายทางอยู่ในแท็บ "งาน" ของบันทึก (ส่วน "ส่งเข้า Zuri Mission Control") ยังไม่มีหน้าแยกใน Settings

#### Hosting

- ปัจจุบัน Zuri self-host ด้วย Docker Compose และเปิดสู่ internet ผ่าน ngrok (ADR-058 ฝั่ง zuri.ai: เลิกพึ่ง Vercel)
- FUNG ล็อกโฮสต์ตาม base URL ที่ลงทะเบียน จึงต้องใช้ **โดเมนคงที่** (ngrok reserved domain, โดเมนของ VPS หรือ production domain ของ Vercel)
  URL ที่เปลี่ยนทุกครั้งที่รีสตาร์ทหรือทุก deploy ใช้ไม่ได้
- ทุกแบบต้องเป็น `https://` ที่ใช้ certificate จาก CA สาธารณะ ไม่รับ self-signed และไม่รับ `http://`
- ถ้าย้ายไป Vercel: ใช้ production domain, ตั้ง Deployment Protection และ firewall ให้รับ request จาก FUNG ที่มี bearer ได้
- ไม่ใช้ proxy และไม่ตาม redirect ไปโฮสต์อื่น; ตั้ง timeout ต่อ call เพื่อไม่ให้ UI ค้างเมื่อ internet ช้า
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
   - ปลายทางที่มีกลไกกันซ้ำในตัว (Zuri ผ่าน `trace.idempotencyKey`, §6.2): ส่งซ้ำอัตโนมัติได้เมื่อ network ล้ม
   - ปลายทางที่ไม่รับ: ถ้าส่งไปแล้วแต่ไม่รู้ผล (timeout หลังส่ง) สถานะเป็น `unknown`
     ไม่ส่งซ้ำอัตโนมัติ และ UI ให้ผู้ใช้ตรวจในระบบปลายทางก่อนกด "ส่งอีกครั้ง"
5. ผลแต่ละรายการบันทึกใน `meeting_task_dispatches` (สำเร็จพร้อม `external_ref`/`external_url` หรือ error code)
   และแสดงทีละรายการ ไม่ rollback รายการที่สำเร็จแล้ว
6. ยกเว้น Zuri: ส่งทั้งชุดในคำขอเดียว และ Zuri บันทึกทั้งชุดหรือไม่บันทึกเลย (§6.2)

### 7.2a สิ่งที่ตัดสินใจตอนทำ P4: Trello และ Notion (2026-11-29)

- โค้ดอยู่ใน `task_trackers.rs` บนตาราง schema v19 เดิม ไม่มี schema ใหม่:
  `base_url` = origin คงที่ของระบบ, `workspace_code` = board / database id,
  `project_code` = Trello list id / Notion data source id, `workstream_code` = date property ของ Notion
- หนึ่งโปรเจกต์มีปลายทางได้ระบบละหนึ่งที่ (`trello:<project_id>`, `notion:<project_id>`)
- Endpoint ต่อระบบ (นอกนี้ถูกปฏิเสธก่อนออกจากเครื่อง):

  | ระบบ | ทดสอบ / เลือกที่ลงงาน | สร้างงาน | Auth |
  | --- | --- | --- | --- |
  | Trello | `GET /1/boards/{id}` (ชื่อบอร์ด + ลิสต์ที่เปิดอยู่) | `POST /1/cards` | header `Authorization: OAuth oauth_consumer_key, oauth_token` (API key + token) ไม่ใส่ใน URL |
  | Notion | `GET /v1/databases/{id}` (รายชื่อ data source) แล้ว `GET /v1/data_sources/{id}` ทีละแหล่ง (title property + date properties) | `POST /v1/pages` (parent = `data_source_id`) | `Bearer` integration token, `Notion-Version: 2026-03-11` |

- ตั้งค่า 2 ขั้น: ใส่ลิงก์บอร์ด/database + token แล้วบันทึก → กด "ทดสอบการเชื่อมต่อ" เพื่อเลือกลิสต์ (Trello)
  หรือ data source + date property (Notion; เลือก data source เมื่อ database มีมากกว่าหนึ่งแหล่ง, title property ใช้ id คงที่ `title`) แล้วบันทึกที่ลงงาน.
  Trello: หลังทดสอบสำเร็จ เก็บ board id 24 hex ที่ Trello ตอบกลับแทน short link จากลิงก์บอร์ด.
  ปลายทาง Notion ที่บันทึกก่อน 0.5.1 (เก็บชื่อ title property) ต้องกดทดสอบและบันทึกที่ลงงานใหม่
- รับลิงก์ Notion ที่มี `?v=` ได้ โดยใช้ id จาก path ไม่ใช่ view id; รับโดเมน `app.notion.com` (โดเมนลิงก์ของ Notion ตั้งแต่มิ.ย. 2026) ด้วย
- Trello: ชื่อ = `title`, `due` = 17:00 เวลาไทยของ `due_date` เขียนเป็น UTC (`YYYY-MM-DDT10:00:00.000Z`) เพราะวันที่อย่างเดียวถูกอ่านเป็นเที่ยงคืน UTC;
  ผู้รับผิดชอบ ความสำคัญ ที่มา และรหัสอ้างอิงอยู่ใน `desc`.
  Notion: ชื่อลง title property, กำหนดส่งลง date property ถ้าเลือกไว้; ที่เหลือเป็นเนื้อหาหน้า.
  ข้อความยาวถูกแบ่งเป็นก้อนละไม่เกิน 2000 หน่วย UTF-16 (ไม่เกิน 100 ก้อน) ตามข้อจำกัดของ Notion.
  ทั้งสองระบบไม่ส่ง member/user id (§11 Q2)
- ทุกการ์ด/หน้ามี "รหัสอ้างอิง FUNG" (`fung-` + 12 hex จาก idempotency key) ให้ค้นในระบบปลายทางเมื่อผลไม่แน่ใจ
- สถานะ `unknown`: timeout หลังส่ง, อ่านคำตอบไม่ครบ, HTTP 409 หรือ 5xx; preview ถัดไปไม่รวมงานนี้จนผู้ใช้ติ๊ก
  "ตรวจแล้วว่ายังไม่มี ส่งอีกครั้ง" — การส่งซ้ำเขียนทับแถว dispatch เดิม (id ผูกกับ task revision + ปลายทาง)
- หยุดทั้งชุดเมื่อเจอ 401/403/404/429/redirect, เชื่อมต่อไม่ได้ หรือผลไม่แน่ใจ; 400 นับเป็นล้มเหลวเฉพาะงานนั้นแล้วส่งงานต่อไป.
  งานที่ล้มเหลว (ไม่ใช่ `unknown`) กลับเข้า preview รอบถัดไปได้
- เก็บลิงก์กลับ (`external_url`) เฉพาะที่ชี้ไป `trello.com`, `notion.so`, `app.notion.com` หรือ `*.notion.site`; ปุ่ม "เปิดดู" เปิดผ่าน Rust
- Flag แยกต่อระบบ: `FUNG_TASK_DISPATCH_TRELLO=1`, `FUNG_TASK_DISPATCH_NOTION=1` (ต้องมี `FUNG_TASK_DISPATCH=1` ด้วย)
- สถานะการส่งแยกตาม (งาน, ระบบ): ส่งไป Trello แล้วยังส่งเข้า Zuri ได้

### 7.2b ตรวจ contract กับต้นทางจริง (2026-11-29)

ตรวจกับเอกสารทางการของ Trello (developer.atlassian.com, หน้า authorization อัปเดต 2026-10-01) และ Notion
(developers.notion.com: upgrade guide 2025-09-03, changelog) และกับโค้ด Zuri (`F:\zuri.ai`, contract `e88c53df`) แล้วแก้:

- Notion: ย้ายจาก `2022-06-28` ไป data source (ดู §7.2a) เพราะ 2022-06-28 สร้างหน้าใน database ที่มีหลาย data source ไม่ได้
- Zuri commit: timeout หลังส่ง, ไม่ได้คำตอบ (`zuri_no_reply`) หรือ 5xx บันทึกเป็น `unknown` ไม่ใช่ `failed`;
  เชื่อมต่อไม่ได้ (`zuri_unreachable`) ยังเป็น `checked` เพราะคำขอไม่ได้ออกไป. งาน `unknown` กลับเข้า preview ด้วย key เดิม
  และต้อง dry-run ใหม่ก่อน commit
- Zuri commit รอคำตอบได้ 130 วินาที (dry-run ยัง 20 วินาที) เพราะ Zuri ให้ transaction ของ commit ได้ถึง 120 วินาที
- Zuri ตอบ `committed:false` + "Idempotency key ... already used" = Zuri เคย commit key นี้แล้ว → บันทึกเป็น `unknown`
  (`zuri_idempotency_conflict`) ให้ผู้ใช้ตรวจใน Zuri. **ข้อบกพร่องฝั่ง Zuri:** `buildMeetingActionPlan` ประทับ `generatedAt`
  ใหม่ทุกคำขอและรวมในลายนิ้วมือ idempotency ทำให้การส่งซ้ำด้วย key เดิมไม่ได้ `replay:true` (ต้องแก้ใน Zuri)
- Zuri API key ต้องขึ้นต้นด้วย `apik_` (`zuri_key_invalid`) ตรวจตอนบันทึก
- ยังไม่ได้ยืนยันกับบัญชีจริง: วันที่ `due` ของ Trello, short link บอร์ด, และความยาวสูงสุดของชื่อ/รายละเอียดการ์ด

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
- Requirement IDs (ยืนยันเลข 2026-11-29 ว่ายังไม่ถูกใช้บน main; ลงทะเบียนใน `docs/requirements/REGISTRY.md` และ traceability ใน change แรกของ implementation):
  FR-118 ตรวจ/ยืนยัน/ปฏิเสธข้อเสนอ AI · FR-119 มอบหมายผู้รับผิดชอบและกำหนดส่ง ·
  FR-120 ส่งออกไฟล์งาน + Minute of Note `.md` · FR-121 กลไกส่งงานแบบ preview + อนุมัติ และ adapter Zuri ·
  FR-122 adapter Jira, Trello, Notion · FR-123 สถานะการส่งต่องานและกันส่งซ้ำ

### Out of scope

- ดึงสถานะกลับจากระบบปลายทาง (งานเสร็จแล้วใน Jira แล้วสะท้อนกลับ FUNG) — v2
- แก้หรือลบงานในระบบปลายทางจาก FUNG
- Webhook / ส่ง transcript ทั้งบท
- ปลายทางนอกรายการ §6.1 และ generic webhook
- OAuth sign-in กับระบบปลายทาง (v1 ใช้ token ที่ผู้ใช้สร้างเอง)
- เขียนงานผ่าน MCP (`tasks.create`) — MCP connector ยังอ่านอย่างเดียว
- การยืนยันตัวตน speaker อัตโนมัติเพื่อเติมผู้รับผิดชอบ (อยู่ใน speaker-identification spec)
- การแก้ contract หรือ API ฝั่ง Zuri (repo zuri.ai เป็นเจ้าของ; FUNG ใช้ `meeting-action-intake.v1` ตามที่มี)
- เปิด local API ของ FUNG ให้เครื่องอื่นเข้าถึง

## 11. Open questions

1. ~~**ปลายทางแรกคืออะไร**~~ **ตอบแล้ว 2026-11-28:** "Suri" คือ Zuri Mission Control และเริ่มที่ Zuri ก่อน
   P4 คือ Jira, Trello และ Notion; ลำดับในข้อ 8
2. ~~**รายชื่อผู้รับผิดชอบ**~~ **ตอบแล้ว 2026-11-28:** ใช้ชื่อในโปรเจกต์เท่านั้น (speaker ที่ยืนยันแล้วและชื่อที่เคยใช้)
   ไม่ดึงรายชื่อจาก Zuri หรือระบบปลายทาง และไม่เพิ่ม `directory.users.read`
3. ~~**Zuri ดึงหรือ FUNG ส่ง**~~ **ตอบแล้ว 2026-11-28:** Zuri อยู่อีกเครื่อง และให้ FUNG เป็นฝ่ายส่งออก (§6)
   - ~~3a~~ **แทนที่แล้ว 2026-11-29:** เดิมตอบว่า Zuri เพิ่ม MCP server ได้ แต่ผู้ใช้เลือกให้เรียก Zuri API ตรงเหมือนระบบอื่น (ดูข้อ 7)
   - ~~3b~~ **ตอบแล้ว 2026-11-29:** Zuri อยู่บน internet — ใช้ certificate จาก CA สาธารณะ และลง egress register เป็น internet egress (§6, §9)
4. ~~**ส่งหลายรายการด้วยการอนุมัติครั้งเดียว**~~ **ตอบแล้วสำหรับ Zuri 2026-11-29:** contract ของ Zuri รับทั้งชุดต่อการประชุม
   และบันทึกใน transaction เดียว จึงอนุมัติครั้งเดียวต่อชุด (§6.2); ปลายทาง P4 ยังเป็น ≤ 20 รายการต่อ preview (§7.2) จนกว่าจะตัดสินใหม่
5. ~~**`.docx`**~~ **ตอบแล้ว 2026-11-29:** `.md` พอ ไม่ทำ `.docx`; ไฟล์มีเฉพาะงานที่ยืนยันแล้ว ไม่ใส่ข้อเสนอ AI ที่ยังไม่ตรวจ
6. ~~**ลำดับ phase**~~ **ตอบแล้ว 2026-11-28 (ตามข้อ 1):** P1 → P3 → P2 → P4
7. ~~**Zuri API**~~ **ตอบแล้ว 2026-11-29:** ใช้ contract `meeting-action-intake.v1` ที่ Zuri มีอยู่ (§6.2)
   - ~~7a~~ **ตอบแล้ว 2026-11-29:** รับ API key ระดับ tenant ไปก่อน (ความเสี่ยงที่ยอมรับ ดู §6.2 "ตั้งค่าครั้งแรก")
     ขอ key ที่สร้างงานได้อย่างเดียวจาก Zuri ภายหลังเป็นงานแยก
   - ~~7b~~ **ตอบแล้ว 2026-11-29:** ไม่ต้องส่ง `priority` ไป Zuri; ยังเก็บใน FUNG และส่งไปปลายทาง P4 ที่รับได้
8. ~~**ลำดับ adapter ใน P4**~~ **ตอบแล้ว 2026-11-29:** ทำ Trello และ Notion (§7.2a); Jira (Cloud หรือ Data Center)
   ยังไม่ทำ และตัดสินภายหลังถ้าต้องการ

## 12. Acceptance criteria

P1
- Action item ที่ AI เสนอ ยืนยันแล้วกลายเป็นแถว `meeting_tasks` และ edge เป็น `confirmed`; ปฏิเสธแล้ว edge เป็น `disputed` และไม่กลับมาในกล่องงาน
- กดยืนยันข้อเสนอเดิมซ้ำไม่สร้างงานซ้อน; สร้างสรุปใหม่ไม่เขียนทับงานที่ยืนยันแล้ว
- ระหว่างใช้ P1 ไม่มี network connection ใหม่ (ตรวจด้วย test ที่ไม่มี transport หรือ packet capture ใน UAT)

P2
- ไฟล์ `.csv` เปิดใน Excel แล้วภาษาไทยถูกต้อง; Minute of Note `.md` มีตารางงานครบทุกงานที่ยืนยันแล้ว และไม่มีข้อเสนอที่ยังไม่ตรวจ

P3
- Request ที่ส่งไป Zuri จำลองผ่าน `zMeetingActionIntake` (contract fixture ที่คัดลอกจาก zuri.ai พร้อมระบุ commit ต้นทาง) ทุกกรณีทดสอบ
- ไม่มี network ก่อนผู้ใช้กด "ตรวจกับ Zuri"; `commit` ไม่เกิดถ้าผู้ใช้ไม่กดยืนยันหลัง `dry-run`
- `commit` ใช้ `intake` ที่ hash ตรงกับ `dry-run`; แก้งานระหว่างนั้น → ต้อง `dry-run` ใหม่
- ส่งซ้ำด้วย key และเนื้อหาเดิม → Zuri ตอบ `replay: true` และ FUNG ไม่แสดงงานซ้ำ
- ทุก error code ในตาราง §6.2 แสดงข้อความภาษาไทยที่ตรงความหมาย
- ผู้รับผิดชอบที่ยังไม่ผูก → แสดง warning จาก Zuri ก่อนกดส่ง และงานยังสร้างได้โดยไม่มีผู้รับผิดชอบ
- เรียกโฮสต์หรือ path นอกสอง endpoint ใน §6.2 → ถูกปฏิเสธก่อนออกจากเครื่อง
- URL `http://` ถูกปฏิเสธ; certificate ผิด, หมดอายุ หรือ self-signed ถูกปฏิเสธ; redirect ไปโฮสต์อื่นถูกปฏิเสธ
- Zuri ไม่ตอบภายใน timeout → แสดงข้อความภาษาไทย และส่งซ้ำด้วย key เดิมได้โดยไม่เกิดงานซ้ำ
- Payload ไม่มี transcript, `quote` (เว้นแต่ผู้ใช้เลือก), path ในเครื่อง หรือ confidence
- MCP connector เดิมยังปฏิเสธ capability เขียน (test `contract_rejects_unapproved_or_write_capabilities` ยังผ่านโดยไม่แก้)
- ไม่มี listener ใหม่ที่รับ connection จากนอกเครื่อง; local API เดิมยังเป็น loopback only
- ค้นใน log/audit/DB แล้วไม่พบ API key หรือ payload ดิบ
- UAT กับ Zuri จริงบนโดเมนคงที่ก่อนเปิด flag

P4 (ต่อ adapter)
- ส่งงานไประบบจำลองของ Jira / Trello / Notion ได้ request ตรงตาม API ของระบบนั้น
- ส่งไปแล้วไม่รู้ผล → สถานะ `unknown` ไม่ส่งซ้ำอัตโนมัติ
- rate limit จากปลายทาง → หยุดชุดที่เหลือ แสดงข้อความ และส่งต่อได้ภายหลังโดยไม่ซ้ำ
- ทุกข้อของ P3 ที่ไม่เฉพาะกับ contract ของ Zuri ผ่าน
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
| 0.3.0b | The Zuri adapter now uses Zuri's existing `meeting-action-intake.v1` contract: dry-run then commit, a tenant API key, body-level idempotency, one all-or-nothing batch per meeting, Zuri's error codes and identity binding. Hosting notes cover self-host with ngrok (current), a VPS and Vercel. Answers Q4 for Zuri and Q7; adds 7a and 7b. |
| 0.3.1b | Accepted the tenant-wide Zuri API key for now as a recorded risk, with FUNG-side limits; a create-only key is a later Zuri change. |
| 0.3.2b | Priority is not sent to Zuri; it stays in FUNG and goes to P4 destinations that accept it. |
| 0.3.3b | Minute of Note is exported as `.md` only; `.docx` dropped. |
| 0.3.4b | Q8 (P4 adapter order) deferred until before P4; all other questions answered, spec ready for owner approval. |
| 0.4.0 | Owner approved the spec; status beta; FR-118..FR-123 confirmed unused. |
| 0.4.1 | P1 implementation detail: rejected proposals keep a `meeting_tasks` row (`rejected`) so a re-extraction cannot bring them back. |
| 0.4.2 | Recorded P3 implementation choices for the Zuri adapter (per-project destination, generated source user id, derived assignee id, transcript revision hash, no resend after success). |
| 0.4.3 | Recorded P2 implementation choices: Minute of Note sections, decisions from graph nodes, CSV formula guard, hash-only export audit. |
| 0.5.0 | Q8 answered: P4 builds Trello and Notion (Jira deferred). Recorded P4 choices in §7.2a: endpoints, auth headers, two-step setup, field mapping, FUNG reference, unknown/resend rule, stop rules, per-tracker flags. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
|---|---|---|---|---|---|
| 0.1.0b | 2026-11-27 | draft | Proposed task review/assignment and three dispatch paths after the user found no assign/send step in the current build; awaiting owner approval. | d1a1c26 | Claude |
| 0.1.1b | 2026-11-28 | draft | Owner answered Q1 and Q6: Zuri first, phases P1 → P3 → P2 → P4. Q2–Q5 still open. | 568539c | Claude |
| 0.1.2b | 2026-11-28 | draft | Owner answered Q2: assignees from project names only. Q3–Q5 still open. | ae765c3 | Claude |
| 0.1.3b | 2026-11-28 | draft | Owner answered Q3: Zuri is on another machine and FUNG sends out. P3 redesigned as an outbound push; new sub-questions 3a and 3b. | 5b7dd1b | Claude |
| 0.1.4b | 2026-11-29 | draft | Owner answered 3a: Zuri can expose an MCP server with `tasks.create`. 3b, Q4 and Q5 still open. | 64c0de6 | Claude |
| 0.1.5b | 2026-11-29 | draft | Owner answered 3b: Zuri is on the internet. Q4 and Q5 still open. | cd5aab2 | Claude |
| 0.2.0b | 2026-11-29 | draft | Owner chose direct API adapters (Zuri like Jira/Trello/Notion) instead of MCP writes. Q4, Q5, Q7 and Q8 open. | df25573 | Claude |
| 0.3.0b | 2026-11-29 | draft | Aligned the Zuri adapter to Zuri's existing meeting-action-intake.v1 contract. Q5, 7a, 7b and Q8 open. | e2a7a61 | Claude |
| 0.3.1b | 2026-11-29 | draft | Owner accepted the tenant-wide Zuri API key for now (7a). Q5, 7b and Q8 open. | 012a99b | Claude |
| 0.3.2b | 2026-11-29 | draft | Owner answered 7b: no priority for Zuri. Q5 and Q8 open. | e40e11b | Claude |
| 0.3.3b | 2026-11-29 | draft | Owner answered Q5: `.md` is enough. Q8 open. | 5e14794 | Claude |
| 0.3.4b | 2026-11-29 | draft | Owner deferred Q8 to before P4. Awaiting owner approval. | 804d16b | Claude |
| 0.4.0 | 2026-11-29 | beta | Owner approved the spec; implementation may start with P1. | 3e26669 | Claude |
| 0.4.1 | 2026-11-29 | beta | Recorded the `rejected` task status found necessary during P1 implementation. | 6027d8f | Claude |
| 0.4.2 | 2026-11-29 | beta | Recorded P3 implementation choices for the Zuri adapter. | d4921b7 | Claude |
| 0.4.3 | 2026-11-29 | beta | Recorded P2 implementation choices for task file export. | 1b1316b | Claude |
| 0.5.0 | 2026-11-29 | beta | Owner chose Trello and Notion for P4; recorded the adapter choices. | pending | Claude |
