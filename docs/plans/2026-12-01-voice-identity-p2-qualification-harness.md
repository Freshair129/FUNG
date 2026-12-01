---
version: "0.1.0b"
created_at: "2026-12-01"
last_update: "2026-12-01"
status: "beta"
superseded_by: null
attributes:
  domain: "speaker-identity"
  doc_type: "plan"
  scope: "P2 of the voice identity design: model qualification harness, corpus manifest and consent form"
  language: "Thai-first"
---

# Voice identity P2 — เครื่องมือวัดผลโมเดลจำเสียง

แผนนี้ทำ P2 ของ [domain design v0.3.0b §15](../specs/2026-09-21-speaker-identity-domain-design.md#15-ลำดับพัฒนาและ-dependency-gates)
ตาม [qualification protocol](../ai-system/2026-12-01-voice-identity-qualification-protocol.md)
บน branch `feature/voice-identity-p2` ซึ่งแตกจาก `feature/voice-identity-p1` (commit 9c02432, PR #150)

## 1. Authority และขอบเขต

- Owner สั่งเริ่มระยะถัดไปเมื่อ 2026-12-01 ("เริ่มช่วงถัดไปเลย" ส่งผ่าน lead session)
- P2 มีสองส่วน:
  1. **ทำได้ใน repo ตอนนี้:** เครื่องมือวัดผล, รูปแบบ corpus manifest, แบบฟอร์มยินยอม, tests ที่ไม่ใช้โมเดลหรือเสียงจริง
  2. **ต้องรอ owner:** อัดเสียงทีมพร้อมใบยินยอม (OD-03), ทำ reference RTTM, อนุญาตดาวน์โหลดโมเดลสองตัว แล้วรันวัดผลจริง
- ไม่แตะโค้ดแอป ไม่ติดตั้ง `speechbrain` ลง add-on ไม่มี schema ใหม่ ไม่ commit เสียง, embedding หรือผลที่มีชื่อจริง

## 2. สิ่งที่ส่งมอบใน repo

| ไฟล์ | หน้าที่ |
| --- | --- |
| `scripts/voice_identity_qualification.py` | logic ล้วน (stdlib): ตรวจ manifest, อ่าน RTTM/diarization, ช่วงพูดคนเดียว, cluster truth, template, decision, metrics + Wilson 95% CI, calibration grid, artifact ที่ hash ล็อก, gate |
| `scripts/qualify_voice_identity.py` | runner: โหลดโมเดลจาก local cache ตาม revision ที่ pin (offline), ฝัง embedding ใน memory, เขียน artifact/report |
| `tests/voiceIdentityQualification.test.py` | 30 tests ไม่ใช้ torch/โมเดล; รันผ่าน `npm run test:voice-identity-qualification` ใน CI |
| `tests/fixtures/voice-identity/qualification-manifest.example.json` | ตัวอย่าง manifest ที่ผ่าน validator |
| `docs/ai-system/voice-identity-p2-consent-form.md` | ร่างแบบฟอร์มยินยอมสำหรับ corpus (ต้องให้ owner ตรวจก่อนใช้) |

## 3. กติกาที่เครื่องมือบังคับ

- Manifest มีแค่รหัส `spk-NN`; key อื่น (เช่น `name`) ถูกปฏิเสธ
- ทุกคนต้องมี consent ref + วันที่ลงชื่อ + `withdrawn: false`; ถ้าถอน ต้องเอาข้อมูลคนนั้นออกก่อนรัน
- 3–5 คน, อย่างน้อย 1 คนอยู่นอก gallery และห้าม enroll คนนั้น, คนใน gallery มี enrollment ≥ 3 คลิป
- ต้องมี calibration และ test meetings และครอบคลุมเงื่อนไข thai / code_switch / system_channel / shared_mic / overlap
- Path ต้องอยู่ใต้ corpus root และไฟล์เสียง/RTTM ห้ามซ้ำกันระหว่าง item (กันเสียง test ไปปนใน enrollment หรือ calibration)
- Model revision ต้องเป็น commit hash 40 ตัว และต้องอยู่ใน cache แล้ว (script ไม่ดาวน์โหลด); C1 โหลด `pytorch_model.bin` จาก snapshot ที่ pin
- Calibration stage รับเฉพาะ S2; test stage รับเฉพาะ S3 และต้องใช้ artifact ที่ hash ตรง, candidate/revision/preprocessing/corpus/gallery/dimension เดียวกัน และ SHA-256 ของ manifest + ไฟล์ enrollment ต้องเท่ากับตอน calibrate
- Test stage วัดได้ครั้งเดียวต่อ artifact: script สร้าง `<artifact>.test-done` แบบ exclusive ก่อนวัด; มีอยู่แล้ว → หยุด
- Artifact hash เป็น SHA-256 ธรรมดา: จับการแก้ไขหรือใช้ไฟล์ผิด แต่กันคนที่ตั้งใจคำนวณ hash ใหม่ไม่ได้ owner ต้องจด `artifactSha256` ลง verification report **ก่อน** รัน test
- Embedding และ template อยู่ใน memory เท่านั้น; speechbrain เขียน hyperparams ลง temp dir ไม่ใช่ HF cache
- Metrics นับทุก cluster:
  - cluster ปน (impure) ที่ถูกเสนอชื่อ นับเป็นเสนอชื่อผิด
  - เสียงที่ไม่อยู่ใน manifest (`other`) นับเป็นคนนอก gallery
  - coverage = เสนอชื่อ ÷ cluster ทั้งหมด
  - รายงาน cluster ที่ไม่มีช่วงพูดคนเดียว และคนใน gallery ที่ไม่ถูกวัดเลย
- Gate มี 3 ผล:
  - `fail`: calibration ไม่ feasible, ไม่เสนอชื่อเลย หรือ wrong-name > 1%
  - `inconclusive`: เสนอชื่อน้อยกว่า 30 ครั้ง
  - `pass`: นอกนั้น
  - รายงาน Wilson 95% CI upper bound และ `ciUpperWithinGate` คู่กัน; corpus 3–5 คนแทบไม่มีทางได้ upper bound ≤ 1% จึงเป็น pilot ที่ owner ตัดสินเอง

Preprocessing ID: `pcm16k-mono-s16le.enroll-whole-max30s.meeting-nonoverlap-1s-max30s.v2` คือ WAV 16 kHz mono 16-bit; enrollment ใช้ทั้งคลิป (คนเดียวพูด) 30 วินาทีแรก; meeting ใช้ช่วงที่ diarization ให้คนเดียวพูด ≥ 1 วินาที รวมไม่เกิน 30 วินาทีต่อ cluster (diarization turns ทำหน้าที่แทน VAD crop)

## 4. ขั้นตอนที่ owner ต้องทำ (blocked จนกว่าจะเสร็จ)

1. ตรวจและอนุมัติแบบฟอร์มยินยอม แล้วให้ทีม 3–5 คนลงชื่อ เก็บใบยินยอมนอก repo
2. อัดเสียงตาม protocol §3 (S1/S2/S3) แปลงเป็น WAV 16 kHz mono 16-bit เก็บนอก repo
3. ทำ reference RTTM ต่อ meeting (ใครพูดช่วงไหน ด้วยรหัส `spk-NN`)
4. เขียน `manifest.json` ตามตัวอย่าง
5. รัน `scripts/diarize.py` ต่อ meeting เก็บ JSON เป็น `<item-id>.json`
6. อนุมัติให้ดาวน์โหลด C1 และ C2 ที่ revision ที่ pin ลง environment แยก (ไม่ใช่ add-on)
7. รัน calibrate แล้ว test ต่อ candidate; เขียน verification report ใน `docs/verification/` จาก JSON (ไม่มีชื่อจริง)

## 5. Verification ของรอบนี้

- `npm run test:voice-identity-qualification` — 30/30; `ciCoverage` 4/4; `test:voice-identity-contract` 7/7
- Agent review (อ่านโค้ด + รัน snippet) พบ 6 ข้อหนัก แก้แล้ว:
  - gate ไม่สนจำนวน suggestion
  - impure/other ไม่ถูกนับ
  - coverage ใช้ตัวหารผิด
  - ไฟล์ซ้ำข้าม split ได้
  - artifact ไม่ผูก corpus
  - test รันซ้ำได้ด้วย `--out` ใหม่

**ยังไม่ได้ทำ / ข้อจำกัด**

- ยังไม่ได้รันกับโมเดลจริงหรือเสียงจริง: `Embedder` (pyannote 4 / speechbrain) ยังไม่ผ่านการทดลอง อาจต้องแก้ตาม version ที่ติดตั้งจริง
- ตรวจเงื่อนไข (overlap ฯลฯ) จากผลรวม calibration+test ไม่ได้ตรวจแยกแต่ละ split
- ไม่ตรวจว่า diarization JSON ยาวตรงกับ WAV
- id ของ item/consent ref ไม่ได้กันการใส่ชื่อจริง (เช่น `alice-1`) ต้องใช้รหัสตามตัวอย่าง

## Version Diff

| Version | Change |
| --- | --- |
| 0.1.0b | First P2 harness plan. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0b | 2026-12-01 | beta | P2 qualification harness, manifest rules and consent form draft; real runs blocked on owner corpus. | working-tree | CLAUDE |
