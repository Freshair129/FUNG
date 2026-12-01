---
version: "0.1.2b"
created_at: "2026-12-01"
last_update: "2026-12-01"
status: "beta"
superseded_by: null
attributes:
  domain: "speaker-identity"
  doc_type: "plan"
  scope: "P1 of the voice identity design: meeting roster and recording-scoped name resolver"
  language: "Thai-first"
---

# Voice identity P1 — รายชื่อผู้เข้าประชุมและการใช้ชื่อที่ยืนยันแล้ว

แผนนี้ทำ P1 ของ [domain design v0.3.0b §15](../specs/2026-09-21-speaker-identity-domain-design.md#15-ลำดับพัฒนาและ-dependency-gates)
บน branch `feature/voice-identity-p1` ซึ่งแตกจาก PR #149 (`docs/voice-identity-spec`, commit 3991559)

## 1. Authority และขอบเขต

- Owner อนุมัติ design v0.3.0b แล้ว และสั่งเริ่มระยะถัดไปเมื่อ 2026-12-01 (ข้อความ "เริ่มช่วงถัดไปเลย" ส่งผ่าน lead session)
- Owner เลือกขอบเขต P1 = **รายชื่อ + ชื่อตอนกดเอง**: ทำ roster ครบ และใช้ชื่อที่ยืนยันแล้วเฉพาะงานที่ผู้ใช้กดเองขณะปลดล็อก; งานอัตโนมัติยังใช้ Speaker 1/2
- ไม่มีงานเสียง ไม่มี schema ใหม่ ไม่แตะ voice tables ของ P0 contract

## 2. ของเดิมที่ใช้ต่อ (ตรวจใน source)

| ส่วน | สถานะ |
| --- | --- |
| People directory (`participant_profiles`, encrypted, revisioned) | มีแล้ว: create/update/archive |
| Manual speaker→person links (`speaker_identity_links`, `manual_review`) | มีแล้ว: propose/confirm/reject/unlink พร้อม evidence staleness |
| Vault + owner unlock (`AppState.meeting_owner_session`) | มีแล้ว |
| `recording_participants` (schema_v11) | **มีตาราง แต่ไม่มีโค้ดอ่าน/เขียน** |
| ชื่อใน subtitle export / summary / graph | **ใช้ `speakers.display_name` ระดับ project เสมอ** (`transcript_export::load_cues`, `meeting_intel::load_segments`, `graph_build`) |

`speakers` ถูก upsert ตาม `(project_id, key)` ดังนั้น speaker id เดียวกันใช้ซ้ำได้หลาย recording ใน project เดียวกัน การ resolve ชื่อจึงต้องกรองด้วย `recording_id` เสมอ

## 3. Tasks

### T1 — Native roster service

- `list_recording_participants(storage, session, scope)` และ `set_recording_participants(storage, session, request)` ใน `genesis_adapter.rs`
- เก็บ person ref ด้วย `seal_person_identity` (people_metadata key, AAD ผูก vault/scope/entity/revision) ไม่เก็บชื่อหรือ profile id เป็น plaintext
- `set` รับรายการ profile id ทั้งชุด + `expectedRevision` ของ roster; เพิ่ม/ถอนเป็น revision ใหม่ (ถอน = row revision ใหม่ที่ไม่ active ไม่ลบประวัติ) ปฏิเสธ profile ที่ไม่ active หรืออยู่คนละ vault
- `match_enabled` เป็น `false` เสมอใน P1 (ใช้จริงใน P4)
- Tauri commands `meeting_people_roster_list` / `meeting_people_roster_set` ผ่าน `meeting_owner_session`; ล็อกอยู่ → `LOCAL_OWNER_LOCKED`
- Tests: round-trip ผ่าน `InMemoryIdentityKeyBackend`, revision conflict, archived profile rejected, recording อื่นไม่เห็น roster นี้, ไม่มี plaintext profile id ใน row

### T2 — Recording-scoped link และ resolver

**ปัญหาที่พบใน review (B2):** link เดิมผูกกับ `attribution_json.speaker_cluster_id` ของ transcript snapshot ซึ่ง ingest เขียนเป็น `"unknown"` เสมอ และ recording ที่มีแค่ `transcript_segments` ไม่มี scope ใน snapshot เลย ส่วน subtitle/summary อ่านชื่อจาก `transcript_segments.speaker_id` (= `speakers.id`) ชื่อที่ยืนยันจึงไม่เคยถูกใช้

**Link design ที่ใช้ (ไม่มี schema change, head ยังเป็น 19):**

| ส่วน | ค่า |
| --- | --- |
| ผู้พูดที่ผูก | `speaker_identity_links.speaker_id` = `transcript_segments.speaker_id` ของ recording นี้ ซึ่งต้องเป็น `speakers` row ของ project เดียวกัน (Speaker 1/2 จาก diarization หรือ channel speaker) ห้าม `"unknown"`/ค่าว่าง |
| Scope | `project_id + recording_id + vault_id`; `meeting_session_id` (FK บังคับ) = meeting session ล่าสุดของ recording ณ ตอน propose ใช้เป็น AAD เท่านั้น |
| Evidence | `recording-speaker:v1:{token}:{sha256}` — digest ของ segment ids/ช่วงเวลา และ `speaker_turns` (id/ช่วง/status/revision/run) ของผู้พูดนั้นใน recording นี้; token = 48 bit แรกของ digest ใช้เป็น `expectedEvidenceRevision` |
| Stale | diarize ใหม่, ย้าย segment, แก้เวลา หรือ profile เปลี่ยน/archive → stale; แก้ข้อความอย่างเดียวไม่ stale (design §6.2.2 แยก text revision จาก speaker evidence) |
| AAD | scope `{project}::{recording}::{meeting_session}::recording_speaker`, model context `recording_speaker:{speaker}:{digest}` |
| Link เดิม | evidence format `local-revision:` (รวมที่ผูก `"unknown"`) แสดงเป็น `stale` ไม่ถอดรหัส ไม่ใช้ตั้งชื่อ ยืนยันไม่ได้ (`PEOPLE_LINK_EVIDENCE_STALE`) ปิดได้ด้วย "ปิดรายการเก่า" |
| หนึ่งคนต่อผู้พูด | propose ถูกปฏิเสธถ้ามี pending/confirmed ที่ยัง current ของผู้พูดเดียวกันใน recording; confirm ถูกปฏิเสธถ้ามี confirmed current อื่น (`PEOPLE_SPEAKER_LINK_ALREADY_CONFIRMED`); resolver ไม่ตั้งชื่อถ้ามี confirmed current มากกว่าหนึ่ง |
| ปิดรายการ stale | `reject` บน confirmed ที่ stale → `revoked` |
| ทุก transition | confirm/reject/unlink reseal person ref ที่ revision ใหม่ รายการที่ปิดแล้วจึงยังแสดงชื่อได้; ถอดรหัส link รูปแบบใหม่ไม่ได้ (กุญแจไม่พร้อม) → `PEOPLE_LINK_UNREADABLE` และไม่เปลี่ยนสถานะ; list แสดงสถานะเดิม ไม่ใช่ stale |
| Label ใน UI | เลือกจาก `earlierFormat` + status ไม่ใช่จากการถอดรหัสสำเร็จ; row ที่อ่านไม่ได้ทั้งแถวถูกข้ามและนับใน `skippedLinkCount` |

- คำสั่ง People ทั้งหมด (list/propose/confirm/reject/unlink) และ roster รับ `MeetingRecordingScope { projectId, recordingId }` ฝั่ง TS ใช้ `MeetingScope` ตัวเดียวกัน แผง People จึงใช้ได้กับ recording ที่ import จากไฟล์ด้วย
- `resolve_confirmed_speaker_names(storage, session, project_id, recording_id) -> HashMap<speaker_id, ResolvedName>` อ่าน link ของ recording นี้เท่านั้น ใช้เฉพาะ `confirmed` ที่ current; ถอดรหัสไม่ได้ให้ข้าม
- Tests: e2e propose→confirm ผ่าน native inner functions ที่แผงใช้ แล้ว `load_cues_named` / summary segments แสดงชื่อเฉพาะผู้พูดนั้นใน recording นั้น (recording ที่สองใช้ `speakers.id` เดียวกันยังเป็น Speaker 1); re-diarization ทำให้ stale; link `"unknown"` เดิมไม่ตั้งชื่อ; status อื่น/archived ไม่ใช้; ambiguity ไม่ตั้งชื่อ

### T3 — ใช้ชื่อเฉพาะงานที่ผู้ใช้กดเอง

- Job engine เก็บชุด job id ที่ผู้ใช้ขอ "ใช้ชื่อบุคคล" ไว้ใน memory (ไม่ลง DB); หาย ตอน restart = กลับเป็น anonymous ซึ่งปลอดภัย
- Flag ถูกตั้งพร้อมกับใส่ job ลง schedule (worker เริ่มงานโดยไม่มี flag ไม่ได้) และลบเมื่อ job ถึงสถานะสุดท้ายหรือถูกยกเลิก
- Dedupe ใช้ job เดิมเฉพาะเมื่อทางเลือกชื่อเหมือนกัน; คำขอแบบมีชื่อจะไม่เกาะ job ที่กำลังรัน (อาจอ่านชื่อไปแล้ว) แต่เข้าคิวงานใหม่ต่อท้าย
- เพิ่มพารามิเตอร์ `useConfirmedNames` (default false) ให้คำสั่ง UI ที่ enqueue export และ summary regenerate; ตั้ง flag ได้เฉพาะเมื่อ owner ปลดล็อกอยู่ตอนกด
- ตอนรัน: ถ้า job มี flag **และ** `meeting_owner_session` ยังปลดล็อกอยู่ → `load_cues` / `load_segments` ทับชื่อด้วยผล T2; ไม่งั้นใช้ชื่อเดิม
- ผลแบบมีชื่อแยกจากผล anonymous: สรุปเขียนเฉพาะไฟล์ `meeting-<id>-named.md` (+ `export_artifacts`) ไม่เขียน `summaries`/`model_runs` ซึ่ง panel สรุปและ task export อ่าน; ซับไตเติลใช้ `transcript-<id>-named.srt/.vtt`; job สรุปแบบมีชื่อรายงาน path ใน job event และไม่ส่ง `live-summary`; ถ้า resolve ไม่ได้ชื่อเลย งานเป็น anonymous ปกติ
- Flag ถูกจองใน state ก่อน commit job row (คืนเมื่อ commit ล้ม) งาน anonymous ที่เจอ row ระหว่าง commit จึงไม่ reuse งานที่ขอชื่อ
- งานอัตโนมัติ (auto-summary หลังประชุม, graph build) ไม่ได้ flag จึงไม่เปลี่ยนพฤติกรรม
- Tests: flag + unlocked → ชื่อบุคคล; flag + locked → ชื่อเดิม; ไม่มี flag → ชื่อเดิม; restart ทิ้ง flag

### T4 — UI

- `MeetingPeoplePanel`: ส่วน "ผู้เข้าประชุมนี้" เป็น checklist ของ profile ที่ active, บันทึกด้วย expectedRevision, แสดง conflict (รวม CAS `expected frontier conflict`) เป็นภาษาไทยให้ "โหลดใหม่"; การกด People action อื่นไม่ล้างติ๊กที่ยังไม่บันทึก (ตัดเฉพาะ profile ที่ถูก archive)
- ปุ่มส่งออกซับไตเติลและปุ่มสร้างสรุปใหม่: ตัวเลือก "ใช้ชื่อบุคคลที่ยืนยันแล้ว" แสดงเฉพาะเมื่อปลดล็อก
- Frontend tests ตามแบบ `tests/meetingIntelligenceUi.test.mjs`

## 4. สิ่งที่ไม่ทำใน P1

- ชื่อบุคคลในกราฟ และใน auto-summary (คงเป็น Speaker N ตาม design §9.3)
- การทำ stale ให้ summary/export เก่าเมื่อ link เปลี่ยน (P4 ตาม design §10)
- per-person key และ crypto shredding ของ people (ไปพร้อม voice keys ใน P3)
- recording ที่ยังไม่มี meeting session (เช่น import จากไฟล์ก่อนเปิดแอปใหม่) list ผู้พูดได้ แต่ propose ได้ `PEOPLE_MEETING_SESSION_UNAVAILABLE` จนกว่า stream adoption ตอนเปิดแอปสร้าง legacy session ให้; ไม่สร้าง session เองใน P1
- migration/ถอดรหัส link รูปแบบเดิม: ไม่ทำ เพราะ link เดิมผูกผู้พูด `"unknown"` ซึ่งไม่ใช่ตัวตนจริง ผู้ใช้ต้องผูกใหม่
- การแสดงชื่อในหน้า transcript review เอง (ยังใช้ `speakers.display_name`) — ชื่อบุคคลใช้เฉพาะ export/summary ที่ผู้ใช้กด
- ตรวจ split/merge cluster ก่อนยืนยัน (design §6.2.4) — P1 อาศัย evidence digest ทำให้ link stale แทน
- การแก้ข้อความ utterance แบบ v2 (live capture) ผ่าน `revise_meeting_transcript` เขียน `transcript_segments.speaker_id = null` อยู่แล้ว (พฤติกรรมเดิม) segment นั้นจึงหลุดจาก speaker และ link กลายเป็น stale; segment แบบเดิมแก้ข้อความผ่าน `correct_transcript_segment` ไม่ stale
- ไฟล์ export/summary แบบมีชื่อที่เขียนไปแล้วไม่ถูกลบหรือทำ stale เมื่อ unlink (P4 ตาม §10)

## 5. Privacy note

ไฟล์ export และ summary ที่ผู้ใช้ขอแบบมีชื่อจะมีชื่อบุคคลเป็น plaintext เหมือน `speakers.display_name` ที่ผู้ใช้ตั้งเองในปัจจุบัน ระบบเขียนชื่อเฉพาะเมื่อผู้ใช้เลือกเองขณะปลดล็อก

## 6. Verification

- `cargo test` ส่วนที่เกี่ยวข้อง (genesis_adapter people/roster/resolver, job_engine, transcript_export, meeting_intel)
- `cargo fmt --check`, `git diff --check`
- `npm run test:meeting-intelligence-contract`, `npm run test:voice-identity-contract`, frontend tests ที่แตะ
- Exit gate ตาม design: ใช้ได้ offline โดยไม่ลงทะเบียนเสียง; ข้าม recording ไม่สลับคน; encrypted payload/revision tests ผ่าน
- Independent agent review ก่อนรายงานว่าเสร็จ

## Version Diff

| Version | Change |
| --- | --- |
| 0.1.0b | First P1 plan after owner chose roster + names on user-initiated output. |
| 0.1.1b | Links bind to the recording's `transcript_segments` speaker with a segment/turn evidence digest; recording-level People/roster scope; job flag dedupe rules; deferred items. |
| 0.1.2b | Named output kept apart from anonymous summary rows/files; flag reserved before job commit; reseal on every link transition; decrypt failure never changes state. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0b | 2026-12-01 | beta | P1 plan: roster service, recording-scoped resolver, user-initiated named export/summary, UI. | working-tree | CLAUDE |
| 0.1.1b | 2026-12-01 | beta | Review fixes B1/B2: link design bound to real transcript speakers, recording scope, job flag rules. | working-tree | CLAUDE |
| 0.1.2b | 2026-12-01 | beta | Re-review fixes: separate named outputs, flag reservation, link reseal/unreadable handling. | working-tree | CLAUDE |
