---
version: "0.1.1b"
created_at: "2026-12-01"
last_update: "2026-12-01"
status: "draft"
superseded_by: null
attributes:
  domain: "speaker-identity"
  doc_type: "plan"
  scope: "P2 speaker-embedding model qualification for FUNG Desktop voice identity"
  language: "Thai-first"
---

# Voice identity — P2 model qualification protocol

เอกสารนี้เป็นส่วนหนึ่งของ P0 ตาม [domain design §15](../specs/2026-09-21-speaker-identity-domain-design.md#15-ลำดับพัฒนาและ-dependency-gates)
กำหนดวิธีเลือก speaker-embedding model หนึ่งตัวก่อนเริ่ม P3 (enrollment) ยังไม่มีการดาวน์โหลด model หรืออัดเสียงในรอบนี้
ตัวเลขทุกตัวด้านล่างเป็นเป้าหมายหรือวิธีวัด ไม่ใช่ผลที่ผ่านแล้ว

## 1. Prerequisites

| Item | Owner | สถานะ |
| --- | --- | --- |
| Owner approval ของ domain design v0.3.0b | Boss | อนุมัติ 2026-12-01 |
| Consent record ต่อผู้พูดทุกคนใน corpus (OD-03) | Boss | ยังไม่เริ่ม |
| `pyannote.audio` runtime add-on ติดตั้งได้ (PR #137) | — | มีใน main; package UAT ยังเปิด |
| Machine snapshot ของเครื่องที่ใช้วัด (CPU/GPU/RAM/OS) | ผู้รัน benchmark | เก็บตอนรัน |

## 2. Candidates

| ID | Model | License (ตาม model card) | เหตุผล |
| --- | --- | --- | --- |
| C1 | `pyannote/wespeaker-voxceleb-resnet34-LM` | CC-BY-4.0 | ใช้ runtime family เดียวกับ diarization add-on; ไม่ต้องเพิ่ม stack |
| C2 | `speechbrain/spkrec-ecapa-voxceleb` | Apache-2.0 | baseline ที่ใช้กันแพร่หลาย; ต้องเพิ่ม `speechbrain` ถ้าชนะ |

ก่อนวัด ต้อง pin exact revision (commit hash) ของทั้ง model และ dependency และตรวจ gated terms ของ artifact ที่ใช้จริง
ไม่ติดตั้ง C2 ลง production add-on ระหว่างการวัด ใช้ environment แยกนอก installer

## 3. Corpus (OD-03: เสียงทีมที่ยินยอม)

- ผู้พูด 3–5 คนที่ลงชื่อยินยอมเป็นลายลักษณ์อักษร ระบุวัตถุประสงค์ "ทดสอบโมเดลจำเสียงของ FUNG" ระยะเก็บ และสิทธิ์ถอนตัว
- อย่างน้อย 1 คนอยู่**นอก** gallery (ไม่ enroll) เพื่อวัด open-set false accept
- แต่ละคน 3 sessions คนละวันหรือคนละไมค์:
  - S1 enrollment: 3 ช่วง × 10–30 วินาที อ่านข้อความ/พูดอิสระ ไมค์ใกล้
  - S2 calibration: ประชุมจริงหรือจำลอง 10–15 นาที
  - S3 test: ประชุมจริงหรือจำลองแยกต่างหาก 10–15 นาที
- ต้องมีอย่างน้อย: ภาษาไทยล้วน, ไทย–อังกฤษสลับ, เสียงผ่านโปรแกรมประชุม (system channel), ไมค์ห้องตัวเดียวหลายคน, เสียงซ้อน
- เก็บนอก repo ใน directory ที่ owner กำหนด ไม่ commit เสียง ไม่ใส่ชื่อจริงในไฟล์ผล ใช้รหัส `spk-01` …
- ห้ามใช้ช่วง enrollment มาวัดความแม่นของตัวเอง และห้ามใช้ S3 ปรับ threshold

## 4. Procedure

1. Pin revisions, บันทึก hash ของ model และ preprocessing (`16 kHz mono`, VAD crop, normalization) — ต้องเหมือนกันทั้ง enrollment และ matching
2. สร้าง template ต่อคนจาก S1 ด้วยแต่ละ candidate
3. รัน diarization เดิม (`speaker-diarization-3.1`) บน S2/S3 แล้วดึง embedding จาก clean non-overlap speech ของแต่ละ cluster
4. ใช้ S2 กำหนด threshold + top1/top2 margin ต่อ candidate (calibration artifact เป็น JSON ที่มี model hash)
5. Freeze policy แล้ววัดบน S3 ครั้งเดียว
6. บันทึกผลเป็น verification report ใน `docs/verification/` พร้อม machine snapshot

## 5. Metrics และ gate

| Metric | วิธีวัด | Candidate gate |
| --- | --- | --- |
| Wrong-name suggestion rate | cluster ที่ระบบเสนอชื่อผิดคน ÷ cluster ที่ระบบเสนอชื่อ | ≤ 1% พร้อม denominator และ 95% CI |
| Out-of-gallery false accept | cluster ของคนนอก gallery ที่ถูกเสนอชื่อ | รายงานแยก; เป้า 0 ใน corpus นี้ |
| Missed-known rate | cluster ของคนใน gallery ที่ได้ `unknown` | รายงาน; ใช้กำหนด minimum useful coverage |
| Coverage | cluster ที่ได้ข้อเสนอชื่อ ÷ cluster ทั้งหมด | ต้องไม่ผ่าน gate ด้วยการคืน unknown ทั้งหมด; owner กำหนดขั้นต่ำหลัง pilot |
| Diarization DER | แยกจาก identity metrics | รายงานอย่างเดียว |
| Latency / RTF / peak RAM / VRAM / disk | ต่อ candidate บนเครื่องจริง | รายงาน; ต้องไม่บล็อก capture |

ด้วย corpus 3–5 คน ตัวเลขมี CI กว้าง รายงานต้องบอกตรง ๆ ว่าเป็น pilot ไม่ใช่การรับรองความแม่นทั่วไป

## 6. Exit

- เลือก candidate หนึ่งตัว พร้อม revision, preprocessing ID, dimension, calibration artifact hash และ license note
- ถ้าไม่มี candidate ผ่าน gate: P3 ยังเริ่มได้เฉพาะ manual workflow; automatic suggestions ปิดไว้ตาม domain design §8
- Owner รับทราบผลก่อนเริ่ม P3

## 7. Harness

- Logic: `scripts/voice_identity_qualification.py` (tests: `npm run test:voice-identity-qualification`)
- Runner: `scripts/qualify_voice_identity.py --stage calibrate|test` (offline, model ต้องอยู่ใน cache ที่ revision ที่ pin)
- Manifest ตัวอย่าง: `tests/fixtures/voice-identity/qualification-manifest.example.json`
- แบบฟอร์มยินยอม (ร่าง): [voice-identity-p2-consent-form.md](voice-identity-p2-consent-form.md)
- แผนและขั้นตอนของ owner: [P2 harness plan](../plans/2026-12-01-voice-identity-p2-qualification-harness.md)

## Version Diff

| Version | Change |
| --- | --- |
| 0.1.1b | Linked the P2 harness, manifest example and consent form draft. |
| 0.1.0b | First P2 protocol from owner decision OD-03. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.1b | 2026-12-01 | draft | Linked harness, manifest example and consent form draft. | working-tree | CLAUDE |
| 0.1.0b | 2026-12-01 | draft | Initial qualification protocol for WeSpeaker vs ECAPA on a consented internal Thai corpus. | working-tree | CLAUDE |
