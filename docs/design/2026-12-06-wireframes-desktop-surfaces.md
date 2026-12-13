---
version: "1.0.0b"
created_at: "2026-12-06,Claude"
last_update: "2026-12-06,Claude"
status: "beta"
superseded_by: null
attributes:
  domain: "desktop-ui"
  doc_type: "wireframe"
  scope: "Desktop shell, Home, Live, Review, Output, Appearance, Companion, Pairing, Recovery, tasks, meeting intelligence"
---

# FUNG wireframes — Desktop surfaces

Structural wireframes with state tables, derived from source on 2026-12-06
(`src/App.tsx`, `src/components/desktop/*`, `LiveMeetingPanel`,
`MeetingIntelligencePanel`, `MeetingPeoplePanel`, `RecoveryNotice`,
`DevicePairingPanel`). Labels are exact UI strings. The shell anatomy and the 18
user flows stay owned by the [flow contract](2026-10-16-desktop-navigation-and-flows.md);
this document adds the per-screen detail it lacks. Not acceptance evidence: no
native run was made. Settings and MCP are in
[Settings wireframes](2026-12-06-wireframes-settings-and-mcp.md); flows are in
[wireflows](2026-12-06-wireflows-all-systems.md).

## 1. Studio frame (DesktopShell)

```text
[skip link: ข้ามไปยังเนื้อหาหลัก]
+- CaptureStrip (aria "สถานะการบันทึก") only when capture != inactive ----+
|  title  | [กลับไปประชุมสด] [หยุดบันทึก → กำลังหยุด... → หยุดแล้ว]        |
+------------------------------------------------------------------------+
| <main> one landmark                                                    |
|   RecoveryNotice slot                                                  |
|   SurfaceIntro (review / output / appearance only)                     |
|   action-error box: ทำรายการไม่สำเร็จ + message + รหัส                  |
|   LiveStatusNotice (live, review) when status error/unavailable        |
|   StudioHome | LiveWorkspace | RecordingReview | Output | Appearance   |
+------------------------------------------------------------------------+
| dock: FUNG | หน้าหลัก | ประชุมสด | บันทึกย้อนหลัง | ผู้ช่วย AI |          |
|       [โครงการ ▾] [ตั้งค่า] [เพิ่มเติม ▾] [ย่อ][ซ่อนลงถาด][ปิดแอป]          |
+------------------------------------------------------------------------+
overlays: Companion · Settings drawer · Pairing dialog · ClosingNotice · NavigationGuard
```

**CaptureStrip title states:** กำลังเตรียมการบันทึก · ยังบันทึกเสียงอยู่ · กำลังหยุดบันทึก ·
กำลังประมวลผลเสียงช่วงสุดท้าย · หยุดบันทึกแล้ว. Stop error:
"หยุดบันทึกไม่สำเร็จ: … (รหัส …)"; unconfirmed: "ยังยืนยันไม่ได้ว่าการบันทึกหยุดแล้ว".

**More menu:** group "ไฟล์และการจัดเก็บ": นำเข้าไฟล์ · ส่งออก (disabled until a recording is
selected in history, or a project is chosen) · ตำแหน่งจัดเก็บ. Group "อุปกรณ์และลักษณะ":
จับคู่อุปกรณ์ · ลักษณะ · บัญชี (opens Settings).

### 1.1 Project menu (ProjectPanel)

```text
โครงการ · พื้นที่ในเครื่อง
 [โครงการที่เลือก ▾ เลือกโครงการ]      บันทึกที่เลือก: ยังไม่ได้เลือก | เลือกไว้แล้ว | รอจับคู่กับโครงการ
 (มีเซสชันบันทึกอยู่)                    [ปิดรายการโครงการ]
```

| State | Title / body |
| --- | --- |
| loading | กำลังอ่านโครงการในเครื่อง / รายการโครงการกำลังโหลดอยู่ … |
| error | อ่านโครงการไม่สำเร็จ + message + รหัส |
| unavailable | รายการโครงการยังไม่พร้อมใช้งาน / พื้นที่นี้ต้องอ่านจาก FUNG Desktop … |
| idle | ยังไม่ได้อ่านรายการโครงการ / รอข้อมูลจากเจ้าของพื้นที่ทำงาน |
| empty | ยังไม่มีโครงการในเครื่อง / เริ่มจากประชุมสดหรือนำเข้าไฟล์ … |
| ready | select + project facts |

### 1.2 Navigation guard (modal)

Appears when capture is active and the target leaves the capture context: any surface
except Live, project change, Settings, Account, Pairing, Close app, opening an action item.

```text
ยังบันทึกเสียงอยู่   (role=dialog, "ต้องยืนยันก่อนออก")
ปลายทางคือ “{label}” เลือกว่าจะบันทึกต่อ หยุดให้เรียบร้อยก่อนออก หรืออยู่หน้านี้
[อยู่หน้านี้ (default, Esc)] [อัดต่อและออกจากหน้านี้] [หยุดแล้วออก → กำลังยืนยันการหยุด...]
error: หยุดบันทึกยังไม่สำเร็จ — เซสชันยังอยู่หน้านี้ …
```

## 2. Home

```text
+- hero ------------------------------------------------------------------+
| พื้นที่ของคุณ                                        [เลือกโครงการ]       |
| YOUR QUIET SPACE   ฟังทุกเรื่องสำคัญ                                      |
| facts: N โครงการ | Local first | {สถานะการบันทึก}                        |
| [เริ่มประชุม]  help: เปิดพื้นที่ประชุมก่อนเริ่มบันทึกเสียง                  |
| shortcuts: ประชุมสด · นำเข้าเสียง · ย้อนฟัง   [ดูบันทึก]                   |
+- การประชุมครั้งถัดไป (always empty state) --------------------------------+
| ยังไม่มีข้อมูลปฏิทิน · วันและเวลา — · ผู้เข้าร่วม — · หัวข้อ —  [เริ่มประชุมสด] |
+- พื้นที่ในเครื่อง ---------------------------------------------------------+
| โครงการทั้งหมด N · สถานะ · โครงการ [button] · การจัดเก็บ: ในเครื่องของคุณ    |
+- งานจากทุกการประชุม (AI, N รายการ) ----------------------------------------+
| up to 4 task buttons: [เร่งด่วน|มีกำหนดส่ง|ไม่ระบุลำดับ] title · meeting · project · date |
|   ผู้รับผิดชอบ X | ยังไม่ระบุ · หลักฐาน N ช่วงเสียง                          |
| note: รายการจาก AI เป็นข้อเสนอ …            [ตรวจและมอบหมาย]              |
+--------------------------------------------------------------------------+
```

| Region | States |
| --- | --- |
| Live label | กำลังบันทึก · พร้อมเริ่มงาน · กำลังอ่านสถานะ · อ่านสถานะการบันทึกไม่สำเร็จ · สถานะการบันทึกยังไม่พร้อมอ่าน |
| Task pool | loading กำลังอ่านรายการงานจากประชุม · unavailable เปิด FUNG Desktop เพื่ออ่านรายการงานในเครื่อง · error อ่านรายการงานไม่สำเร็จ · empty ยังไม่มีงานที่ AI สกัดจากการประชุม |
| Next meeting | no calendar source is wired; never shows an invented appointment |

## 3. Live (LiveWorkspace inside LiveMeetingPanel)

Header: "พื้นที่ประชุมสด · Live Meeting" / "บันทึกเสียงการประชุม", phase label, m:ss timer,
[หยุดบันทึก] while running, [กลับไปหน้าหลัก]. Latest error banner `label — msg`.

Phase labels: พร้อมเริ่มประชุม · กำลังเริ่มบันทึก · กำลังบันทึก · กำลังบันทึก — การถอดสดมีปัญหา ·
กำลังประมวลผลเสียงช่วงสุดท้าย · กำลังหยุดบันทึก · หยุดบันทึกแล้ว · เกิดข้อผิดพลาด.
Native missing: "เปิด FUNG Desktop เพื่อบันทึก".

Tabs: **ตั้งค่าบันทึก** · **ข้อความ N** · **ข้อมูลและถาม**.

### 3.1 Tab ตั้งค่าบันทึก — standard sources

```text
การบันทึกในเครื่อง · เริ่มการบันทึกเมื่อพร้อม
[x] ฉันจะแจ้งผู้ร่วมประชุมก่อนบันทึกเสียง   (default checked)
เสียงที่บันทึก: ( ไมค์อย่างเดียว | เสียงระบบ | เลือกรายแอป (ทดลอง) | อุปกรณ์เฉพาะต่อแอป )
[รีเฟรชอุปกรณ์]  (กำลังอ่านรายการ…)
อุปกรณ์ไมโครโฟน [ค่าเริ่มต้นระบบ ▾]      (stale: อุปกรณ์เดิม — ไม่พร้อมใช้งาน)
อุปกรณ์เสียงระบบ [ ▾]  | แอปที่กำลังส่งเสียง [เลือกแอป… ▾]
ภาษา [ตรวจอัตโนมัติ|ไทย|อังกฤษ]   รูปแบบ transcript สด [ช่วงเสียงเดิม (เสถียร)|แสดงข้อความระหว่างพูด (revisioned)]
[● เริ่มประชุม]   disabled when: busy, not acknowledged, capture unavailable, app mode without a valid app
```

Source tabs are locked while capturing. Per-app mode is marked experimental.
Reasons shown: "เลือกแอปที่กำลังส่งเสียงและรองรับการจับเสียงรายแอปก่อนเริ่ม", "เริ่มบันทึกไม่ได้ในสถานะนี้ (reasonCode)".

### 3.2 Tab ตั้งค่าบันทึก — routed mode (อุปกรณ์เฉพาะต่อแอป)

```text
help: Windows Volume mixer ...        loading: กำลังอ่านรายการแอปและอุปกรณ์เสียง…
ไมโครโฟน [ไม่บันทึกไมโครโฟน ▾]        restore note: นำเส้นทางล่าสุดกลับมาแล้ว · ตรวจเส้นทางอีกครั้งก่อนเริ่มบันทึก
เส้นทาง 1: แอป [▾]  อุปกรณ์เสียงปลายทาง [▾]  ชื่อแหล่งเสียง [≤64]   readiness line
เส้นทาง 2: (same)  [ลบเส้นทาง]            [เพิ่มเส้นทาง] (max 2)
[ตรวจเส้นทาง] → ตรวจเส้นทางสำเร็จ · ตรวจใหม่หากแก้ไขรายการนี้
[● เริ่มบันทึก | กำลังเริ่มบันทึก…]
```

Readiness lines: รอให้แอปเริ่มเล่นเสียงผ่านอุปกรณ์นี้ · พร้อมบันทึก · ยังไม่มีสถานะเส้นทาง.
Disabled reasons: เลือกแอป อุปกรณ์เสียง และชื่อแหล่งเสียงให้ครบก่อนตรวจเส้นทาง · ต้องยืนยันการแจ้งผู้ร่วมประชุมก่อนเริ่ม ·
ตรวจเส้นทางและยืนยันสถานะปัจจุบันก่อนเริ่มบันทึก · เลือกโครงการก่อนเริ่มบันทึก / ยังไม่ได้เลือกโครงการ — จะสร้างโครงการใหม่ให้เมื่อเริ่มบันทึก.
Start errors: ปิดเครื่องเล่นเสียงก่อนเริ่มบันทึก (Review player must close first).
Destination device options are disabled when system default ("อุปกรณ์เริ่มต้นของระบบ") or
already chosen by another route.

### 3.3 While capturing

| Mode | Monitor |
| --- | --- |
| Standard | LiveChannelWaveform per channel (ไมโครโฟน, เสียงที่เลือก · {dev}); meter text รอสัญญาณเสียง or %; empty ยังไม่มีตัวอย่างเสียงจากช่องนี้ |
| Routed | text status only: สถานะ · ระยะเวลา · per-source "ไมโครโฟน · พร้อมบันทึก · เสียงที่บันทึกได้ X วินาที"; level meter per source while recording (B-32: `role="meter"`, Thai text alternative, outside the live region) and note "แถบระดับเสียงแสดงเฉพาะค่าความดัง ไม่เก็บและไม่ส่งเสียงจริง"; firstFailure; คำเตือนการบันทึก |
| Routed waiting | กำลังตรวจสถานะการบันทึกผ่านอุปกรณ์เฉพาะ… / กำลังเริ่มบันทึกผ่านอุปกรณ์เฉพาะ… |

After routed stop (App action notices, in order of the pipeline):
บันทึกเสียงแล้ว · กำลังรอเริ่มถอดความ… → กำลังถอดความเสียงจากการบันทึก… N% →
กำลังโหลด transcript ในบันทึกย้อนหลัง… (then Review opens on the new recording).
Failure variants: บันทึกเสียงแล้ว แต่ส่งงานถอดความเข้าคิวไม่สำเร็จ · บันทึกเสียงแล้ว · ยังไม่มีงานถอดความในคิว ·
บันทึกสิ้นสุดสถานะ X · ไม่เริ่มถอดความอัตโนมัติ · โหลดบันทึกย้อนหลังใหม่ไม่สำเร็จ · อ่านสถานะงานถอดความไม่สำเร็จ.

### 3.4 Tab ข้อความ

Eyebrow หลักฐานเสียง · ข้อความที่ยืนยันแล้ว · N รายการ. Rows `m:ss · channel`
(ไมโครโฟน | เสียงระบบ | ไฟล์ | เสียงที่บันทึกไว้), speaker or ไม่ระบุชื่อ, text.
[กลับไปข้อความล่าสุด] when scrolled away. States: กำลังอ่านข้อความที่บันทึกไว้... ·
empty "ยังไม่มีข้อความที่ยืนยันจากเสียงในขณะนี้" (running) / "ยังไม่มีข้อความของการบันทึกนี้" ·
overflow notice "ข้อความสดบางส่วนมาเร็วเกินขอบเขตที่เก็บไว้ — ข้อมูลที่แสดงอาจไม่ครบ".

### 3.5 Tab ข้อมูลและถาม

```text
ตอนนี้กำลังคุยเรื่อง   topic · ประเด็นค้าง · งานที่พูดถึง · โมเดล · "ข้อมูลนี้ไม่ถูกเก็บเป็นประวัติ"
                       empty: รอข้อมูลสด — หัวข้อเป็นข้อมูลชั่วคราว ไม่ถูกสร้างย้อนหลัง
ถามเฉพาะการบันทึกนี้   [textarea ≤4000, n/4000] [ถาม | กำลังค้น...]
                       answer + sources "mm:ss–mm:ss · อ้างอิง N" | ยังไม่มีหลักฐานเพียงพอในบันทึกนี้
                       "คำตอบนี้เป็นการอนุมานจากข้อมูลในเครื่อง · แหล่งอ้างอิง N ช่วงเสียง"
สรุปของการบันทึกนี้    [สรุปใหม่]  ภาพรวม · ประเด็นสำคัญ · งานที่ต้องทำ
ExternalMeetingToolsPanel (see Settings doc, section 12)
```

Summary states: กำลังอ่านหรือสร้างสรุปในเครื่อง... · การสรุปยังไม่พร้อมใช้งานในสถานะนี้ ·
ยังไม่ได้โหลดสรุป… · ยังไม่มีสรุปสำหรับการบันทึกนี้ · malformed section "ข้อมูลส่วนนี้มีรูปแบบไม่สมบูรณ์ …" + ดูข้อความดิบอย่างปลอดภัย.

### 3.6 Leave dialog (inside Live)

"ยังบันทึกเสียงอยู่ — การปิดหน้านี้จะไม่หยุดเสียงโดยอัตโนมัติ" with
[อัดต่อและออกจากหน้านี้] [หยุดแล้วออก] [อยู่หน้านี้]; busy note
"กำลังตรวจหรือเปลี่ยนสถานะการบันทึก โปรดรอสักครู่ก่อนหยุดแล้วออก".

## 4. Review (RecordingReview)

```text
+- list ----------------------------+- detail ------------------------------+
| โครงการที่เลือก {id}               | header: source · date · duration · status |
| pull-to-refresh (Ctrl+R / F5)     |   capture badge: บันทึกเสร็จแล้ว | หยุดแล้ว · มีข้อขัดข้อง |
| rows: source · duration · date    |                      | กำลังหยุด | ยังบันทึกอยู่  |
|   status · channels · warning     | [ผู้ช่วยประชุมในเครื่อง] -> Meeting Intelligence |
| [อ่านรายการถัดไป]                  | tabs: ฟังเสียง | บทถอดเสียง |               |
+-----------------------------------+       สรุปและถาม (สรุป|งาน|ถามบันทึกนี้) | ไฟล์และเครื่องมือ
```

| List state | Message |
| --- | --- |
| no project | เลือกโครงการก่อน / ประวัติบันทึกจะอ่านจากโครงการที่เลือกเท่านั้น |
| loading | กำลังอ่านประวัติ… |
| unavailable | ยังอ่านประวัติบันทึกจาก Desktop ไม่ได้ [ลองอีกครั้ง] |
| error | อ่านประวัติบันทึกไม่สำเร็จ [ลองอีกครั้ง] |
| empty | ยังไม่มีบันทึกย้อนหลังในโครงการนี้ |
| stale + error | รีเฟรชประวัติไม่สำเร็จ [ลองรีเฟรชอีกครั้ง] |

| Detail state | Message |
| --- | --- |
| none selected | อ่านย้อนหลังแบบเลือกเอง / เลือกบันทึกเพื่อเปิดรายละเอียด (read-only, no autoplay) |
| loading / unavailable / error | กำลังอ่านรายละเอียดการบันทึก… / ยังเปิดรายละเอียดจาก Desktop ไม่ได้ / เปิดรายละเอียดการบันทึกไม่สำเร็จ |
| capture warning | พบข้อขัดข้องระหว่างบันทึกเสียง กรุณาตรวจสอบเสียงแต่ละช่องก่อนใช้งาน |

Selecting a row is allowed only after the player close is acknowledged.

### 4.1 ฟังเสียง

```text
เล่นเสียงจากบันทึก · PCM16 WAV เท่านั้น · ไม่มี waveform จำลอง
ช่องเสียง [ไมโครโฟน | ระบบ | ไฟล์ | label · แหล่ง N · รอบ N]
[เปิดเครื่องเล่น] [เล่น] [หยุดชั่วคราว] [ปิดเครื่องเล่น]   seek slider ตำแหน่ง m:ss / m:ss (arrows 5 s)
```

States: เล่นเสียงไม่ได้ระหว่างบันทึก — รอให้สถานะหยุดสมบูรณ์ก่อน · กำลังค้นหาแหล่งเสียง ·
ยังไม่สามารถแสดงแหล่งเสียงแยกได้บน Desktop นี้ · บันทึกนี้ยังไม่มีช่องเสียงที่อ่านได้ ·
มีช่วงเสียงหายหรืออ่านไม่ได้ ระบบคงเวลาเดิมและเติมความเงียบ (lists missing ranges) ·
unavailable ยังไม่รองรับการเล่นเสียงบน Desktop นี้ · error เล่นเสียงไม่ได้ แต่บทถอดเสียงและสรุปยังใช้งานได้ [ลองเปิดเครื่องเล่นอีกครั้ง].

### 4.2 บทถอดเสียง

Rows: time, speaker (or ช่องเสียงยังไม่ระบุผู้พูด), [เปลี่ยนชื่อ] → "ชื่อที่แสดงของผู้พูด" [บันทึกชื่อ];
[แก้ไขข้อความ] → textarea [บันทึกการแก้ไข | กำลังบันทึก…] [ยกเลิก].
States: เลือกการบันทึกเพื่ออ่านบทถอดเสียง · กำลังอ่านบทถอดเสียง… · ยังอ่านบทถอดเสียงจาก Desktop ไม่ได้ ·
อ่านบทถอดเสียงไม่สำเร็จ (+ "กำลังแสดงข้อมูลเดิมที่อ่านได้ก่อนหน้านี้") · บันทึกนี้ยังไม่มีบทถอดเสียงที่อ่านได้ ·
capped "บทถอดเสียงยังไม่ครบ — storage อ่านได้ถึง N ช่วงต่อครั้ง".

### 4.3 สรุปและถาม

- **สรุป:** สรุปของบันทึกนี้. กำลังอ่านสรุป… · ยังไม่ได้อ่านสรุป · ยังอ่านสรุปจาก Desktop ไม่ได้ · อ่านสรุปไม่สำเร็จ · ยังไม่มีสรุปที่ผูกกับการบันทึกนี้; notices for rows from other recordings or unknown attribution.
- **งาน:** MeetingTasksPanel (section 5).
- **ถามบันทึกนี้:** "ไม่ใช้กราฟหรือบริบทสด และไม่เรียก provider อื่นอัตโนมัติ"; คำถาม [≤4000] [ถามบันทึกนี้ | กำลังค้น…];
  errors ยังถามจาก Desktop ไม่ได้ / ถามบันทึกนี้ไม่สำเร็จ; answer "คำตอบจากบันทึกนี้" + ช่วงที่ใช้เป็นหลักฐาน, or ยังไม่มีหลักฐานเพียงพอ.

### 4.4 ไฟล์และเครื่องมือ

```text
ไฟล์ส่งออกทั้งโครงการ: กำลังอ่านรายการไฟล์… | ยังไม่ได้อ่าน | ยังอ่านไม่ได้ | อ่านไม่สำเร็จ | ยังไม่มีไฟล์ส่งออกของโครงการนี้
งานของการบันทึกนี้:
  [x] ใช้ชื่อบุคคลที่ยืนยันแล้ว   (needs unlocked owner vault)
  [ส่งออกบันทึกนี้] export.render      [สร้างสรุปใหม่] summary.generate
  [ถอดส่วนที่ขาด · ทั่วไป] transcript.retry
  [ถอดละเอียด · Thai candidate] transcript.detailed  (needs readiness)
  [แยกผู้พูด] speakers.diarize                         (needs readiness)
  notices: สร้างคำขอ…แล้ว สถานะงาน: … · กำลังส่งคำขอ… · กรุณาปลดล็อก local owner vault ก่อนใช้ชื่อบุคคลที่ยืนยันแล้ว
  readiness: พร้อมแยกผู้พูดด้วย {model} | ยังไม่พร้อมใน FUNG Desktop นี้ | กำลังตรวจสอบความพร้อมของ runtime …
ข้อเสนอจากโหมดละเอียด: [โหลดข้อเสนอ]  เดิม: / ข้อเสนอ: [ปฏิเสธ] [ยอมรับ]   (empty: ยังไม่มีข้อเสนอที่รอรีวิว)
```

## 5. Meeting tasks (Review → สรุปและถาม → งาน)

```text
งานจากการประชุม                                              [เพิ่มงานเอง]
ข้อเสนอจาก AI ยังไม่ใช่งาน จนกว่าคุณจะตรวจและยืนยัน ทุกอย่างเก็บในเครื่องนี้
AI เสนอ รอตรวจ N รายการ   [ยืนยันทั้งหมดที่เห็น -> ยืนยันทั้ง N รายการ… [ยืนยันทั้งหมด][ไม่ใช่ตอนนี้]]
  item: title · AI คาดว่า: X | AI ไม่ได้ระบุผู้รับผิดชอบ · หลักฐาน N ช่วงเสียง  [ตรวจและยืนยัน] [ปฏิเสธ]
ยืนยันแล้ว N งาน
  item: ผู้รับผิดชอบ · ส่ง {date} | ไม่มีกำหนดส่ง · priority · หลักฐาน N | เพิ่มเอง   [แก้ไข] [ยกเลิกงาน]
  dispatch badges: ส่งเข้า Zuri แล้ว · [เปิดดู] for tracker links
edit form "รายละเอียดงาน": ชื่องาน, รายละเอียด, ผู้รับผิดชอบ, กำหนดส่ง, ความสำคัญ (สำคัญมาก/ปกติ/ไม่เร่ง)
   [ยืนยันเป็นงาน | บันทึก | เพิ่มงาน] [ยกเลิก]
ส่งออกงาน: [Minute of Note (.md)] [ตารางงาน (.csv)]  (csv disabled with no confirmed tasks)
```

States: เลือกบันทึกเพื่อดูงานจากการประชุม · กำลังอ่านงานจากการประชุม · load error alert ·
empty ไม่มีข้อเสนอที่รอตรวจ / ยังไม่มีงานที่ยืนยัน. Notices: ยืนยันงานแล้ว · บันทึกการแก้ไขแล้ว ·
เพิ่มงานแล้ว · ปฏิเสธข้อเสนอแล้ว · ยกเลิกงานแล้ว · ยืนยัน N งานแล้ว.

### 5.1 Dispatch to Zuri (shown only when build flag and `task_dispatch_enabled` are on)

```text
ส่งเข้า Zuri Mission Control
 not configured: ยังไม่ได้ตั้งค่าปลายทาง Zuri ของโปรเจกต์นี้ [ตั้งค่า]
 configured: host · workspace · project · id ผู้ใช้ FUNG   [แก้การตั้งค่า] [ดูข้อมูลที่จะส่ง]
 settings form: ที่อยู่ Zuri (https://), workspace, project?, workstream?, API key  [บันทึก][ยกเลิก][ลบปลายทาง]
 step 1 Preview table (no transcript or audio leaves)  [ตรวจกับ Zuri]
 step 2 Dry-run: Zuri ตรวจแล้ว รับได้ N งาน (ยังไม่บันทึกใน Zuri) | Zuri ไม่รับงานชุดนี้   [ส่งเข้า Zuri] only if valid
 step 3 Commit: ส่งเข้า Zuri แล้ว N งาน | Zuri มีงานชุดนี้อยู่แล้ว ไม่ได้สร้างซ้ำ (N งาน)
```

Out of scope for agents in this repo: `F:\zuri.ai` is read-only.

### 5.2 Dispatch to Trello / Notion

```text
ส่งไป {Trello|Notion}
 not configured → [ตั้งค่า];  configured: label · host (· ยังไม่ได้เลือกที่ลงงาน)
 [แก้การตั้งค่า] [ทดสอบการเชื่อมต่อ] [ดูข้อมูลที่จะส่ง] (needs ready + ≥1 confirmed task)
 credentials form: board/database link, (Trello API key), token (stored in Windows credential store)
 after test: target picker (Trello list | Notion data source + date property) [บันทึกที่ลงงาน]
 preview: table + "จะสร้าง N งาน ทีละงาน" (max 20 per send) + JSON details
          unknown-send fieldset: "ไม่แน่ใจว่าส่งถึง … ไหม — ค้นรหัสอ้างอิง…"  per-task re-send checkbox
 [ส่งไป {name} N งาน] [ยกเลิก]
```

## 6. Storage location (Output surface)

```text
ปลายทางไฟล์บันทึก · กำหนดโฟลเดอร์สำหรับไฟล์เสียงใหม่ โปรเจกต์ใหม่ และไฟล์ส่งออก
ปลายทางปัจจุบัน {path | ยังอ่านปลายทางจาก Desktop ไม่ได้}   status
[เลือกโฟลเดอร์] [คืนค่าเริ่มต้น]
notes: เปลี่ยนมีผลกับไฟล์ใหม่เท่านั้น · ไฟล์เดิมไม่ถูกย้าย · ค่าเริ่มต้น: Documents\fung
```

Status: กำลังบันทึก — เปลี่ยนปลายทางไม่ได้ (both buttons disabled) · ปลายทางไม่พร้อมใช้งาน ·
ปลายทางพร้อมเขียน. No native: การเลือกปลายทางไฟล์บันทึกต้องใช้ FUNG Desktop.

## 7. Appearance

Kicker ลักษณะ, h2 ลักษณะและธีม. Selects ธีม (ตามระบบ/สว่าง/มืด), วัสดุ (กระจก/ทึบ),
โปร่ง (เต็ม/ลดความโปร่ง). Theme lives in App; material and transparency live in the shell.
Session scoped: reload resets to Light / Glass / Full.

## 8. Companion (drawer from "ผู้ช่วย AI")

```text
[logo]                                            [ปิด Companion]
chips: PEEK | CONVERSATION | IDLE · IN-APP · THEME
Quiet companion · {MODE}    อยู่กับคุณเสมอ
status: พร้อมอยู่กับคุณ | กำลังบันทึกอยู่ ; มีการเลือกบันทึกไว้แล้ว … | การเปิด Companion ไม่เริ่มการอัดเสียง
[เปิดประชุมสด] -> Live (guarded)     [เปิดตั้งค่า] -> Settings (guarded)
footer: Local-first · ข้อมูลยังอยู่ใน FUNG Desktop
```

No prompt box and no model call. Esc or backdrop closes; Tab is trapped.

## 9. Pairing dialog (More → จับคู่อุปกรณ์)

```text
เชื่อมต่ออุปกรณ์                                   [ปิดการจับคู่อุปกรณ์]
devices: label · platform · authorityState   [trash ยกเลิก {label}]   empty: ยังไม่มีอุปกรณ์ที่เชื่อมต่อ
[สร้างรหัสจับคู่] [รีเฟรช]
waiting: กรอกรหัสนี้บนอุปกรณ์ที่ต้องการเชื่อมต่อ  {code}  เหลือ N วินาที (poll 2 s)
confirmed: เชื่อมต่อ {peer} สำเร็จ
FUNGWIRE: toggle · สถานะ เปิดใช้งาน|ปิดใช้งาน · อุปกรณ์เชื่อมต่อ N · งานที่ทำงาน N
```

Errors: Supabase not configured; ยังไม่ได้ลงชื่อเข้าใช้; เชื่อมต่อบริการบัญชีไม่ได้; ทำรายการอุปกรณ์ไม่สำเร็จ;
รหัสจับคู่หมดอายุหรือถูกยกเลิก; รหัสหมดอายุ — สร้างรหัสใหม่; โหลดสถานะ FUNGWIRE ไม่สำเร็จ;
เปิด/ปิดการเชื่อมต่อไม่สำเร็จ. Enabled FUNGWIRE republishes its endpoint every 60 s.

## 10. Notices that interrupt any surface

**RecoveryNotice** (top of `<main>`; only when interrupted recordings exist; scan failure is silent):
"พบการบันทึกที่ไม่ได้ปิดอย่างถูกต้อง N รายการ", each `id8 · สถานะ · N ช่วงใน ledger · พบไฟล์ค้าง · ไฟล์หาย`
with [กู้คืน → กำลังกู้คืน...]. Result "กู้คืนข้อมูลที่ตรวจสอบแล้ว N แหล่งเสียง รวม N ช่วง";
error "กู้คืนไม่สำเร็จ: …". Review refreshes afterwards.

**ClosingNotice** (alertdialog, replaces Pairing): "กำลังปิด FUNG · รอ{job}ให้เสร็จก่อน" /
"FUNG จะปิดเองเมื่องานนี้เสร็จ"; [ปิดทันที] → "กำลังปิดทันที · งานที่ค้างอาจต้องสั่งใหม่ภายหลัง";
error "ปิดทันทีไม่สำเร็จ: …".

**Import status line** (action notice): เปิด FUNG Desktop เพื่อนำเข้าไฟล์เสียงหรือวิดีโอ ·
กำลังนำเข้าและถอดเสียงในเครื่อง… · นำเข้าและถอดเสียงเสร็จแล้ว — เปิดบันทึกย้อนหลังเพื่อตรวจผล ·
นำเข้าและถอดเสียงไม่สำเร็จ — … · งานนำเข้าถูกยกเลิก · งานนำเข้ายังไม่รายงานผลสุดท้าย.

## 11. Meeting Intelligence (opens over Review)

```text
FUNG · LOCAL MEETING INTELLIGENCE      ผู้ช่วยประชุมในเครื่อง                [ปิด]
banner: ทำงานในเครื่องเท่านั้น · การเข้าร่วม Meet การรับสื่อ และการส่งข้อความ/ลิงก์/ไฟล์ยังไม่พร้อมใช้งาน
+- Transcript ตาม revision ---+- right column ------------------------------------+
| cursor N · revision N       | 1 คลังความรู้ที่เลือก (owner vault + collections)  |
| [โหลดใหม่]                   | 2 People และการตรวจทานผู้พูด                      |
| utterances: speaker · time  | 3 โหมดและความพร้อม                                |
|  rev N · state              | 4 ถามจากหลักฐาน                                   |
|  [แก้ไขข้อความนี้]            | 5 ร่างส่วนตัว                                     |
| gaps: ช่วงเสียงที่ขาดหาย (N) | 6 ตัวอย่างการส่งที่ยังอยู่ในเครื่อง                 |
|                             | 7 ประวัติการทำงาน                                  |
+-----------------------------+---------------------------------------------------+
footer: กำลังทำงาน: {op} | กำลังอ่านสถานะในเครื่อง… | local-only · external provider unavailable
```

Utterance states: ชั่วคราว · ยืนยันแล้ว · ตรวจแก้แล้ว · อ่านอย่างเดียว · ถอนออก; unknown speaker "ผู้พูดไม่ทราบชื่อ".
Warnings: "event บางช่วงยังไม่ครบ…" · "ข้อมูลนี้มาจาก snapshot เดิมที่ยังไม่มี replay cursor" · empty "ยังไม่มี transcript revision สำหรับ recording นี้".

| Card | Controls and states |
| --- | --- |
| 1 Knowledge | vault status (ปลดล็อกผ่านแผงนี้ | ยังไม่ได้ยืนยัน…); select local owner vault; [สร้าง owner vault] [ปลดล็อก vault] [ล็อก vault]; create collection (ระดับข้อมูล internal/confidential, TXT/MD/PDF); per-collection checkbox + อ่านได้ · class | ไม่มีสิทธิ์อ่าน + [นำเข้าเอกสารที่เลือก…] + ผลนำเข้า; metric form (citation, key, org, period, unit, scale, Actual/Budget, value) → [บันทึก Actual/Budget] [คำนวณ Actual เทียบ Budget] → ผลต่าง X% + citations; empty ยังไม่มีคลังความรู้ที่พร้อมเลือก |
| 2 People | locked: ปลดล็อก local owner vault ผ่านแผงนี้เพื่อจัดการ People (all disabled); roster checkboxes [บันทึกผู้เข้าประชุม] [โหลดใหม่]; create profile; rows [แก้ชื่อ] [เก็บเข้าคลัง]; propose link; link status รอตรวจทาน/ยืนยันแล้ว/ปฏิเสธแล้ว/ถอนการเชื่อมแล้ว/หลักฐานหรือโปรไฟล์เปลี่ยนแล้ว; actions [ยืนยัน] [ปฏิเสธ] [ปิดรายการเก่า] [ถอนการเชื่อม]; no scope: ต้องมี transcript revision ในขอบเขตประชุมนี้ก่อน |
| 3 Mode | select โหมดทำงานในเครื่อง (ปิด · สังเกต transcript · สร้างร่างส่วนตัว, disabled with "· ยังไม่พร้อม"); [เริ่มโหมดในเครื่อง | ใช้โหมดนี้ | หยุดโหมดในเครื่อง] [พัก] [เพิกถอนสิทธิ์]; readiness rows incl. external rows always ยังไม่พร้อม (เข้าร่วม Meet, รับสื่อ, ส่งข้อความ, ส่งลิงก์, อัปโหลดไฟล์) |
| 4 Ask | needs unlocked vault and ready status, else "ยังไม่เปิดคำถาม/ร่างส่วนตัว · ต้องปลดล็อก vault…"; question; method (ยกข้อความหลักฐาน | ให้โมเดลท้องถิ่นเสนอคำตอบ + Ollama model name); [สร้างร่างส่วนตัว] |
| 5 Draft | badge ส่วนตัว/ข้อมูลเปลี่ยน/ถูกบล็อก; citations; no verifiable citation ⇒ "ไม่มี citation ที่ตรวจสอบได้ จึงไม่สามารถเตรียมตัวอย่างได้"; [เตรียมตัวอย่างในเครื่อง] |
| 6 Preview | destination, payload hash, scope "local preview only"; [อนุมัติเฉพาะตัวอย่างในเครื่อง] → "อนุมัติตัวอย่างในเครื่องแล้ว · ยังไม่มีการส่งออก" |
| 7 History | ยังไม่มีรายการ; entries สร้างร่างคำตอบส่วนตัว / อนุมัติตัวอย่างในเครื่อง / เพิกถอนสิทธิ์ในเครื่อง |

Local approval is never a provider receipt (see UF-18).

## 12. Known gaps found while drawing these

1. Home "next meeting" has no data source; it is always the empty state.
2. Routed capture has no level meter; status is text only.
3. `ExternalMeetingToolsPanel` is behind a build flag and absent from default builds.
4. Appearance is not persisted across relaunch.
5. Cloud-providers load failures are only logged; no visible error.
6. No wireframe exists yet for MCP-04 remote-start consent (decision pending).

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 1.0.0b | 2026-12-06 | beta | First per-screen Desktop wireframe set with state tables, from source. | working-tree | Claude |
