---
version: "1.0.0b"
created_at: "2026-12-06,Claude"
last_update: "2026-12-06,Claude"
status: "beta"
superseded_by: null
attributes:
  domain: "desktop-ui"
  doc_type: "wireframe"
  scope: "Settings drawer, every settings tab, Product MCP, external meeting tools"
---

# FUNG wireframes — Settings drawer and Product MCP

Structural wireframes with state tables. Derived from source on 2026-12-06
(`src/components/SettingsPanel.tsx` and the panels it hosts). Labels are the
exact UI strings. This is not a visual mock and not acceptance evidence: no
native run was made for this document. The shell, dock and Home/Live/Review
are in the [current flow contract](2026-10-16-desktop-navigation-and-flows.md)
and [Desktop surface wireframes](2026-12-06-wireframes-desktop-surfaces.md).
Flows are in [wireflows](2026-12-06-wireflows-all-systems.md).

## 1. Settings drawer frame

Opens from the dock (Settings, account shortcut or Companion). Right-side drawer,
`role=dialog`, `aria-modal`. Esc, the close button and a click on the overlay close it.
Tab is trapped. Arrow keys, Home and End move between tabs. Focus returns to the opener.

```text
+--------------------------------------------------------------+
| [logo] QUIET ARCHIVE                                    [ X ] |
| ตั้งค่า                                                        |
| ปรับแต่งการทำงานของ FUNG ให้เหมาะกับคุณ                        |
+-----------------+--------------------------------------------+
| การเชื่อมต่อ     |                                            |
| บัญชีและสำรอง.. |   active tab panel (lazy, Suspense:        |
| เสียงพูด         |   "กำลังโหลดการตั้งค่า…")                   |
| ผู้ให้บริการคลาวด์|                                            |
| นำเข้าจากลิงก์   |                                            |
| นำเข้า Zoom      |                                            |
| ระบบและประสิทธิ.. |                                            |
| Product MCP     |                                            |
+-----------------+--------------------------------------------+
| Local-first · ไฟล์เสียง คำถอดความ และโน้ตยังอยู่บนอุปกรณ์นี้   |
+--------------------------------------------------------------+
```

| Tab id | Label | Panel | Section |
| --- | --- | --- | --- |
| `account` (default) | การเชื่อมต่อ | ExternalAccountPanel | 2 |
| `account-login` | บัญชีและสำรองข้อมูล | AccountLoginPanel + BackupPanel | 3, 4 |
| `tts` | เสียงพูด | TtsProviderPanel | 5 |
| `cloud` | ผู้ให้บริการคลาวด์ | CloudProvidersPanel | 6 |
| `fetch` | นำเข้าจากลิงก์ | MediaFetchPanel | 7 |
| `zoom` | นำเข้า Zoom | ZoomPanel | 8 |
| `runtime` | ระบบและประสิทธิภาพ | DiarizationSetupPanel + local API | 9, 10 |
| `product-mcp` | Product MCP | ProductMcpSettings | 11 |

## 2. Connections (`account`)

```text
Account and connections
Keep FUNG local. Connect only when you choose.            [Close]
+- Local workspace stays available ---------------------------+
| Capture, transcripts, notes, GenesisBlockDB stay on device.  |
+- External account  [Ready to connect | Setup pending] -------+
| hint (configured / browser preview has no auth endpoint)     |
| [Open secure account portal | Open account portal]          |
+- Safeguards: Minimal access · Short-lived · Always reversible+
| [Manage or revoke hosted connection]  (always disabled)      |
| footer + link: How account connections work                  |
+--------------------------------------------------------------+
```

| State | Condition | Shown |
| --- | --- | --- |
| Ready | `VITE_SUPABASE_URL` set and web URL is `https://` | badge "Ready to connect", secure portal button |
| Setup pending | otherwise | badge "Setup pending", plain portal button |
| Error | portal open fails | alert: message or "The hosted account portal could not be opened." |

## 3. Account and backup (`account-login`)

```text
บัญชี FUNG                                              [ปิด?]
 signed-out:  [เข้าสู่ระบบด้วย Google]  (busy: กำลังเปิดการเข้าสู่ระบบ…)
 signed-in:   email | ลงชื่อเข้าใช้แล้ว
              ชื่ออุปกรณ์นี้ [FUNG Desktop____]
              status: กำลังเตรียมคำขอลงทะเบียน… | รอการอนุมัติอุปกรณ์จาก Boss…
              [ออกจากระบบ]
 (error line)
--- BackupPanel (section 4) below ---
```

If Supabase is not configured the whole block is replaced by
"บัญชี & อุปกรณ์" with "ยังไม่ได้ตั้งค่า Supabase — เพิ่ม VITE_SUPABASE_URL และ VITE_SUPABASE_ANON_KEY …".
Status polls every 500 ms during `login_pending` and `refreshing`. After login the
panel auto-requests device enrollment once.

## 4. Backup (BackupPanel)

```text
สำรองข้อมูล (Development/Test)
note: local dev/test store, not cloud backup; encrypted before write
status: [สำรองล่าสุดตรวจสอบแล้ว: id | เลือกโฟลเดอร์แล้ว — ยังไม่มีไฟล์… | ยังไม่พร้อมใช้งาน…]
[เลือกโฟลเดอร์ปลายทาง]   รหัสโฟลเดอร์: abcd…
recovery phrase:
   shown-once:  24 words  + "จดรหัสกู้คืน 24 คำนี้เก็บไว้ …"  [ฉันจดรหัสกู้คืนแล้ว]
   else:        [รหัสกู้คืน 24 คำ_____]  [สร้างรหัสกู้คืนใหม่]
[สำรองข้อมูลตอนนี้]
--- if archives exist: ไฟล์สำรองที่ตรวจสอบแล้ว ---
 (o) archiveId · time · size
 [เลือกโฟลเดอร์กู้คืน]  phrase input
 [x] เข้าใจว่าการกู้คืนจะสร้างสำเนาในโฟลเดอร์ใหม่ที่ว่างเท่านั้น …
 [กู้คืนสู่โฟลเดอร์ว่าง]
--- if project selected: ความครบถ้วนของเสียงต้นฉบับ  [ตรวจไฟล์เสียง] ---
```

| State | Rule |
| --- | --- |
| No native bridge | only "การสำรองข้อมูลทำงานได้เฉพาะในแอปเดสก์ท็อป FUNG เท่านั้น …" |
| Backup disabled | busy, state `unavailable`, empty phrase, or generated phrase not yet acknowledged |
| Restore disabled | no archive, no target, empty phrase, checkbox unticked, or busy |
| Warning result | omitted files, or private assets restored without `ownerKeyVerified`, shown as error not success |
| After run | phrase cleared; restore also clears the checkbox |

## 5. TTS providers (`tts`)

```text
ผู้ให้บริการเสียงสังเคราะห์                              [ปิด]
ข้อความสำหรับทดสอบเสียง [ทดสอบระบบเสียง]
( dot ) label · location · เปิดใช้งาน|ปิดใช้งาน
        [ทดสอบ] [แก้ไข] [เปิดใช้งาน|ปิดใช้งาน]
        ✅ สำเร็จ · N ms  |  ❌ message
[เพิ่ม TTS Provider]   -> form: ประเภท(Python Script|REST API|Local Binary), ชื่อ,
        per-kind paths, validation ❌/⚠️, [บันทึก|อัปเดต] [ยกเลิก]
```

Empty: "ยังไม่ได้ตั้งค่า TTS provider / เพิ่ม provider เพื่อใช้งานเสียงสังเคราะห์".
Edit pre-fills the label only; empty fields keep the stored config. Only one test at a time.

## 6. Cloud providers (`cloud`)

```text
ผู้ให้บริการคลาวด์                                        [ปิด]
คีย์ API : 5 cards  Anthropic/LLM · OpenAI/STT · OpenAI/LLM · Custom/STT · Custom/LLM
   card: title, task, [ตั้งค่าแล้ว ✓], (custom: endpoint), API key (password),
         (non-custom: model), [บันทึก] [ลบ if configured]
นโยบายลำดับการประมวลผล: อุปกรณ์นี้ → เดสก์ท็อปที่จับคู่ → คลาวด์
   switch อนุญาตให้ใช้คลาวด์สำหรับถอดเสียง (STT)   switch ... LLM
ขีดจำกัดต่อวัน: [จำนวนครั้งสูงสุดต่อวัน] ถอดเสียงวันนี้ n/cap · LLM วันนี้ n/cap
```

No loading or empty UI. Load failure is only logged. Save failure shows the validation
error or "บันทึกไม่สำเร็จ". Switches save immediately. Defaults: both off, cap 20.

## 7. Import from link (`fetch`)

```text
ดึงสื่อจากลิงก์                                            [x]
lede: only the link and this machine's IP leave the device
 A consent withheld:  detail + [อนุญาตให้ดึงสื่อจากอินเทอร์เน็ต]
 B not installed:     detail only (no action)
 C available:         ลิงก์ (http/https) [https://…]  [ดึงและถอดเสียง]  [ปิดสิทธิ์นี้]
                      note: max N hours, enters custody like imports
```

On success it starts a job and closes the panel. Error line shows the stringified error.

## 8. Import from Zoom (`zoom`)

```text
นำเข้าจาก Zoom                                           [x]
status: ยังไม่ได้เชื่อมต่อ | กำลังเชื่อมต่อ… ยืนยันใน browser | เชื่อมต่อแล้ว | ต้องเชื่อมต่อใหม่
[เชื่อมต่อ Zoom] | [ยกเลิกการเชื่อมต่อ]        (poll 2 s)
revoke warning (Zoom-side revoke failed)
list (connected): topic · time · N นาที · เสียงแยกรายคน ✓ | เสียงรวม  [นำเข้า|กำลังส่ง…|ส่งเข้าคิวแล้ว]
empty: ไม่พบ cloud recording ใน 30 วันที่ผ่านมา
note: queued is not completed import; track in Jobs
```

## 9. System and performance (`runtime`) — speaker separation

```text
การแยกเสียงผู้พูด  [พร้อมใช้ | ยังไม่ได้เปิดใช้]
 loading: กำลังตรวจสอบ…
 blocker runtimeMissing|workerMissing: detail only (not recoverable here)
 Step 1 dependenciesMissing: size note  [เปิดใช้การแยกเสียงผู้พูด]
   installing: progress bar (กำลังดาวน์โหลด a จาก b / กำลังติดตั้ง x/y)  [ยกเลิก]
 Step 2 model missing: links [speaker-diarization-3.1][segmentation-3.0][หน้าการตั้งค่า token]
   [Hugging Face token ____]  note: stored in Windows Credential Manager only
   [ตรวจสอบและดาวน์โหลดโมเดล]
 Ready: model path; [ลบ token (ไม่ต้องใช้แล้ว)] if token stored
 Remove: [ลบการแยกเสียงผู้พูด…] -> confirm: [ลบเฉพาะส่วนเสริม] [ลบทั้งส่วนเสริมและโมเดล] [ไม่ลบ]
```

## 10. System and performance (`runtime`) — local API

```text
Local API runtime status: Running | Stopped        [Start local API]
ฟังไฟล์ที่อัดไว้จากหน้าเว็บ (เครื่องนี้)  127.0.0.1 only
   [แสดงลิงก์เชื่อมต่อเว็บ] -> read-only link + [คัดลอก] (→ คัดลอกแล้ว 2 s)
   copy fail: "คัดลอกอัตโนมัติไม่ได้ — คลิกในช่องลิงก์ … Ctrl+C"
เปิดจากมือถือในวง Wi-Fi เดียวกัน
   [แชร์ให้มือถือ (LAN)] | [ปิดแชร์ในวง LAN]
   LAN on + url: QR (240 px) + link
   LAN on, no ip: "เปิดแล้วที่ {bind} แต่หา IP ในวง LAN ของเครื่องนี้ไม่เจอ …"
```

Revealing the link does not rotate the token. LAN sharing is an explicit opt-in.

## 11. Product MCP (`product-mcp`)

```text
+- FUNG Product MCP ------------------------------------------+
| Port [49175]  [เปิด MCP | ปิด MCP]  [refresh]                |
| (dot) ทำงานอยู่ที่ | ปิดอยู่ · เปิดเองเมื่อพร้อมใช้  <endpoint> |
| ไม่เปิดรับการเชื่อมต่อจาก LAN หรืออินเทอร์เน็ต                 |
+- ออกสิทธิ์ให้ client ---------------------------------------+
| token แสดงครั้งเดียว เก็บใน Windows Credential Manager        |
| ชื่อ client [Codex]                                          |
| สิทธิ์ที่ให้ (none ticked by default)                         |
|  [ ] อ่านสถานะและงาน   workspace.read                        |
|  [ ] ควบคุมงาน         job.control                           |
|  [ ] ดูแหล่งเสียงที่บันทึกได้  capture.control                 |
| [ ] อนุญาตทุกโปรเจกต์   hint: widest | limited to (id) | none |
| [ออก grant ใหม่]                                              |
| created: คัดลอก token นี้ … <token> [คัดลอก token]            |
+- Grant ที่ออกไว้ --------------------------------------------+
| client · scopes · projects          [เพิกถอน | เพิกถอนแล้ว]   |
| empty: ยังไม่มี grant                                         |
+--------------------------------------------------------------+
(role=alert error line)
```

| State | Condition |
| --- | --- |
| Port invalid | outside 49152-65535 disables start; port locked while running |
| Create disabled | busy or empty client name |
| Token | held only in component state; gone on next create or unmount; no re-fetch |
| No project, not all-projects | grant has `projectScope=[]`, cannot read project data |
| Revoke | row stays, button becomes disabled "เพิกถอนแล้ว" |
| Scope drift | `capture.control` currently lists sources only; start/stop arrives with MCP-04 and needs owner decisions |

Planned, not built: remote-start consent dialog in the app (MCP-04 decision 1) and a
separate `capture.read` scope (decision 2). Do not draw them as shipped.

## 12. External meeting tools (inside Live, not a Settings tab)

Hidden unless `VITE_FUNG_EXTERNAL_MEETING_TOOLS` is on. Phases: idle → preview
(one-time approval, expiry) → running → completed | failed | cancelled.

```text
ค้นด้วยเครื่องมือภายนอก                         [ตั้งค่าเครื่องมือ|ปิดการตั้งค่า]
 setup: connector list (empty: ยังไม่มีเครื่องมือ local stdio) [ยกเลิกการเชื่อมต่อ]
        register: id, label, executable path, credential (keyring), capability boxes
        [บันทึกเครื่องมือ]
 pick:  เครื่องมือ [select]  งานที่อนุญาต [select]  task fields
        หลักฐาน: last 5 segments, max 5 selected  (empty: เริ่มประชุมและรอ transcript …)
        [เตรียมคำขอ]
 preview: รอการอนุมัติครั้งเดียว · tool/task/fields/evidence · JSON · 
          [ยกเลิกคำขอ] [เพิกถอนสิทธิ์การประชุม] [อนุมัติและค้นข้อมูล]
 running: กำลังค้นข้อมูล… · การบันทึกเสียงยังทำงานต่อ   [ยกเลิกการค้น]
 done:    ผลจาก {label} · sanitized JSON · Policy: อ่านอย่างเดียว · sources
          [เตรียมคำขอใหม่] [เพิกถอนสิทธิ์การประชุม]
 history: ประวัติการเรียกเครื่องมือ n รายการ (first 8)
```

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 1.0.0b | 2026-12-06 | beta | First full Settings and Product MCP wireframe set with state tables, from source. | working-tree | Claude |
