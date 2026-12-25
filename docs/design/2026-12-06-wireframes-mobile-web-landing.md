---
version: "1.1.0b"
created_at: "2026-12-06,Claude"
last_update: "2026-12-26,Claude"
status: "beta"
superseded_by: null
attributes:
  domain: "mobile-web-ui"
  doc_type: "wireframe"
  scope: "Boot routing, Landing, Web Dashboard, AccountSettings, Mobile app"
---

# FUNG wireframes — Boot, Landing, Web and Mobile

Structural wireframes with state tables, derived from source on 2026-12-06 (section 2 on 2026-12-26)
(`src/main.tsx`, `src/lib/bootstrap.ts`, `src/landing`, `src/web`, `src/mobile`).
Labels are exact UI strings. This is not acceptance evidence: no device, browser
auth or native run was made. Mobile physical-device gates stay in
[Mobile status](../Mobile/IMPLEMENTATION_STATUS.md). Flows are in
[wireflows](2026-12-06-wireflows-all-systems.md).

## 1. Boot and route resolution

| Runtime | Condition | Screen |
| --- | --- | --- |
| Tauri | `?surface=desktop` | Desktop `App` |
| Tauri | `?surface=mobile`, or mobile platform | `MobileApp` |
| Tauri | otherwise | Desktop `App` |
| Browser | `/auth/callback` | AuthCallback |
| Browser | `/app?surface=mobile` / `?surface=desktop` | MobileApp / Desktop App |
| Browser | any other `/app` | AuthGuard → Dashboard |
| Browser | any other path | LandingPage |

Browser mobile, callback and dashboard routes need Supabase config. Without it the
page shows an alert: "ยังไม่ได้ตั้งค่า Supabase สำหรับ surface นี้ กรุณาตั้งค่า
VITE_SUPABASE_URL และ VITE_SUPABASE_ANON_KEY". Tauri shells never require it.
Lazy screens show "กำลังเปิด FUNG…". The tiny-viewport case does not make Desktop
into Mobile.

## 2. Landing page (`/`)

Redrawn from source on 2026-12-26. Visual and copy rules are owned by
[the landing DESIGN.md](../../src/landing/DESIGN.md) and [BRAND.md](../../BRAND.md).

```text
FUNG    วิธีทำงาน · ข้อมูลของคุณ · ดาวน์โหลด            [เข้าสู่ระบบ|avatar]  [เปิด FUNG]
+- #top hero -----------------------------------------------------------------+
| (release line)  ประชุมจบ งานเดินต่อ เสียงไม่ออกจากเครื่อง                          |
|                 lede: "ตามค่าเริ่มต้น ..." + ดูว่าข้อมูลไปไหนบ้าง -> #data          |
|                 [ดูข้อจำกัดและดาวน์โหลด -> #download]  [ดูวิธีทำงาน]              |
|                        memory ribbon (artwork, static)                      |
+- #how-it-works: บันทึก · ถอดเสียง · สรุป + example waveform (a drawing) ---------+
+- #data: Local by default. Connected by choice. + data-flow diagram ----------+
|         สิ่งที่ FUNG ไม่ได้ควบคุม และสิ่งที่ยังไม่ได้พิสูจน์                           |
+- #download: readiness ledger -> limits list -> [ดาวน์โหลด FUNG สำหรับ Windows]  |
|             -> Get-FileHash command + release notes link                    |
+- closing: ฟังให้ครบ เก็บไว้กับคุณ + release notes link --------------------------+
footer: wordmark · release line · วิธีทำงาน · ข้อมูลของคุณ · ดาวน์โหลด
```

| Control | State rule |
| --- | --- |
| Login button | only when Supabase configured and no user |
| Avatar menu | "ตั้งค่าบัญชี" → `/app`; "ออกจากระบบ"; closes on outside click or Escape |
| Header nav | hidden under 768px (the same links are in the footer) |
| Hero primary button | scrolls to `#download`; does not start a download |
| Windows download | version and size from `src/lib/release.ts`; limits list directly above the button |
| Readiness label | "พร้อมใช้" only for claims approved in BRAND.md, otherwise "ทดลอง" |
| Loading / error | none defined |

## 3. Auth gate and callback

```text
AuthGuard:   loading -> LoadingScreen (logo + spinner)
             unauthenticated -> redirect "/"
             authenticated -> Dashboard
AuthCallback: loading "กำลังเข้าสู่ระบบ..." -> success redirect /app
              error "เข้าสู่ระบบไม่สำเร็จ กรุณาลองใหม่"  [กลับหน้าแรก]
```

## 4. Web Dashboard (`/app`)

```text
+- topbar: logo [Web]                                 [avatar ▾] -+
|   menu: ตั้งค่าบัญชี | ออกจากระบบ                               |
| ยินดีต้อนรับสู่ FUNG Web  {display name}                         |
+- เริ่มบันทึก -------------------------------------------------+
| [เริ่มอัด]  (กำลังขอใช้ไมค์… | กำลังบันทึก…)                     |
| recording: timer · level meter · [หยุดและบันทึก]                |
| rows: audio · [ถอดเสียงที่ desktop] [ดาวน์โหลด] [ลบ] [ส่งใหม่]  |
+- ไฟล์ล่าสุด (desktop local API) -------------------------------+
| unconfigured: [http://127.0.0.1:PORT/#TOKEN ___] [เชื่อมต่อ]    |
| ready: project > recording rows, channel group ไมค์/เสียงระบบ/ไฟล์ + <audio> |
| footer: เชื่อมต่อกับ {baseUrl}  [ตัดการเชื่อมต่อ]                 |
+- อุปกรณ์ที่จับคู่ --------------------------------------------+
| device rows [ยกเลิก]                                          |
+---------------------------------------------------------------+
```

| Tile | States and exact messages |
| --- | --- |
| Recorder | unsupported: "เบราว์เซอร์นี้อัดเสียงไม่ได้ (ต้องมี MediaRecorder และ IndexedDB)"; empty: "ยังไม่มีไฟล์ที่อัดในเบราว์เซอร์นี้"; mic or format errors shown inline |
| Transcribe-at-desktop | disabled until desktop link is ready (tooltip "เชื่อมต่อ FUNG desktop ในช่อง “ไฟล์ล่าสุด” ด้านล่างก่อน"); uploading "กำลังส่งไฟล์ไป desktop…"; running "desktop กำลังถอดเสียง… N%"; offline "ส่งไป desktop แล้ว — เชื่อมต่อ desktop อีกครั้งเพื่อดู transcript"; done "ถอดเสียงแล้ว · N ช่วง …"; none "desktop ไม่พบคำพูดในไฟล์นี้"; failed "ถอดเสียงที่ desktop ไม่สำเร็จ — {error}" |
| Local files | unconfigured hint "เปิดแอป desktop → Settings › Runtime → Start local API → คัดลอก “ลิงก์เชื่อมต่อเว็บ” …"; bad link "ลิงก์ไม่ถูกต้อง — …"; loading "กำลังโหลดรายการจาก desktop…"; empty "desktop ยังไม่มีไฟล์ที่อัดไว้"; error [ลองใหม่][ตัดการเชื่อมต่อ]; missing audio "ไม่มีไฟล์เสียงในเครื่องสำหรับรายการนี้" |
| Devices | loading "กำลังโหลดรายการอุปกรณ์…"; error "โหลดรายการอุปกรณ์ไม่สำเร็จ — ไม่ใช่ว่าไม่มีอุปกรณ์" + [ลองใหม่]; empty "ยังไม่มีอุปกรณ์ที่จับคู่" |

## 5. AccountSettings overlay (Web)

```text
[<] ตั้งค่าบัญชี                                              [X]
โปรไฟล์   ชื่อแสดง [____ max 120]  อีเมล (read-only)  [บันทึก]
          ok "บันทึกแล้ว" | err "ไม่พบ session" / "บันทึกไม่สำเร็จ"
บัญชีที่เชื่อมต่อ  "Google — เชื่อมต่อแล้ว" | "ไม่มีบัญชีที่เชื่อมต่อ"
BackupPanel (only native bridge; browser gets the "desktop only" note)
อุปกรณ์ที่จับคู่  rows [ยกเลิก]  loading / error [ลองใหม่] / empty
```

Esc, back, X and backdrop close. Dashboard reloads profile and devices on close.

## 6. Mobile app shell

State: `tab` (default `home`), shared `capture` state across tabs, theme cycle
system → light → dark (`fung.mobile.theme.v1`). A 10 s poll updates the Desktop trust chip.

```text
+----------------------------------+
|  active screen                   |
|                                  |
+----------------------------------+
| หน้าหลัก | ไฟล์ | (พูด) | โน้ต | อุปกรณ์ |   aria "เมนูหลัก"
+----------------------------------+
Nested, no nav slot: timeline, graph  (nav highlights nothing there)
```

Reach: `graph` from the Notes header icon; `timeline` from CaptureScreen "ไทม์ไลน์"
(after completion) and note detail "เปิดไทม์ไลน์ที่เกี่ยวข้อง". Story and processing
studios open from inside Timeline.

### 6.1 Home

```text
FUNG                          พร้อมใช้งานบนมือถือ
วันนี้   [waveform]   (big mic)  "กดค้างเพื่อพูด" | "กำลังบันทึก" + clock
[เริ่มบันทึก]  [สร้างโน้ต]
ล่าสุด  [ดูทั้งหมด]  up to 5 recordings + latest note
```

| State | Message |
| --- | --- |
| Loading | "กำลังโหลดงานล่าสุด…" |
| Error | "โหลดงานล่าสุดไม่สำเร็จ" + message |
| Empty | ยังไม่มีงานบันทึก — กด "เริ่มบันทึก" … |
| Gap | mic label says hold-to-talk but is a plain click |

### 6.2 Files (tab `files`)

Title "ไฟล์ที่บันทึกไว้", note "ทุกไฟล์อยู่บนเครื่องนี้ · N รายการ". Row tap expands
RecordingPlayer (one open, autoplay). Row disabled unless completed, tooltip
"ยังบันทึกไม่เสร็จ". Error "โหลดรายการไม่สำเร็จ". Empty "ยังไม่มีไฟล์ที่บันทึกไว้" + [เริ่มบันทึก].

### 6.3 Capture (tab `voice`)

```text
[<] บันทึกเสียง
 chip: พร้อมบันทึกบนอุปกรณ์ | กำลังบันทึกบนอุปกรณ์ | หยุดชั่วคราว
 timer HH:MM:SS     [live waveform]
 line: บันทึกปลอดภัยถึง {clock} | เสียงจะถูกเก็บไว้ในอุปกรณ์นี้ก่อนเสมอ
 idle/completed:  (เริ่มบันทึก | อัดไฟล์ใหม่)
 active:          (โน้ต) (หยุดชั่วคราว|เล่นต่อ) (หยุดและบันทึก)
 completed: "บันทึกลงเครื่องแล้ว · {clock}" + RecordingPlayer + [ดูไฟล์ทั้งหมด] [ไทม์ไลน์]
 safe card: N ส่วนเสียงที่ยืนยันแล้ว · ทุก checkpoint ตรวจสอบได้และกู้คืนแยกส่วนได้
 recovery alert (see below)
```

State machine: `idle → preparing → recording ⇄ paused → finalizing → completed`,
failure → `recovery_required`. Backend order: native capture → native recorder → web
`getUserMedia` fallback (MediaRecorder, 5 s chunks). Stop waits up to 50 × 100 ms for
the native recorder, then seals. Save is automatic on stop; there is no save button.

| Recovery stage | Title | Body |
| --- | --- | --- |
| `native-stop` | หยุดการบันทึกไม่สมบูรณ์ | ส่วนเสียงที่ยืนยันแล้วยังอยู่ในเครื่อง — แตะ "เริ่มบันทึก" เพื่อกลับเข้าเซสชันเดิมแล้วกดหยุดอีกครั้ง |
| `native-start` + permission | ยังไม่เริ่มบันทึกเสียง | Android กำลังขอสิทธิ์ไมโครโฟน โปรดอนุญาตแล้วแตะเริ่มบันทึกอีกครั้ง |
| `native-sync` | ยังไม่เริ่มบันทึกเสียง | การยืนยัน checkpoint จาก native recorder ขัดข้อง เสียงที่ยืนยันแล้วจะยังคงอยู่ |
| default, `web-permission` | ยังไม่เริ่มบันทึกเสียง | ไม่สามารถเปิดตัวบันทึกเสียงได้ กรุณาลองใหม่หรือตรวจสิทธิ์ไมโครโฟน |

### 6.4 Notes (tab `notes`) and Graph

```text
พื้นที่ส่วนตัว / โน้ต        (graph icon "เปิดกราฟความสัมพันธ์") (+ "สร้างโน้ตใหม่")
[ค้นหาโน้ตและหลักฐาน]  chips: ล่าสุด · ยืนยันแล้ว · ข้อเสนอ  (static, no handlers)
note rows -> detail layer: รายละเอียดโน้ต · หลักฐานต้นทาง · สถานะความรู้
             (ข้อเสนอจากระบบ — รอการยืนยัน | ยืนยันแล้ว)  [เปิดไทม์ไลน์ที่เกี่ยวข้อง]
create sheet: ชื่อโน้ต · เขียนสิ่งที่ต้องจำ… · [บันทึกบนอุปกรณ์] (needs title)
Graph: GenesisBlockDB / ความสัมพันธ์ · SVG nodes · legend ยืนยันแล้ว/อนุมาน/ขัดแย้ง/ข้อเสนอจากระบบ
       inspector: โหนดที่เลือก · N ความสัมพันธ์ที่ตรวจสอบย้อนกลับได้
```

No empty or error state for notes or graph. Sparkles button in detail is inert.

### 6.5 Devices (tab `devices`)

```text
signed-out:  เครือข่ายภายใน / อุปกรณ์
             เข้าสู่ระบบเพื่อจับคู่อุปกรณ์  [เข้าสู่ระบบด้วย Google เพื่อจับคู่อุปกรณ์]
             (busy: รอการยืนยันในเบราว์เซอร์…)  Appearance panel
signed-in:   header (+ "จับคู่กับ Desktop")
             account card [ออกจากระบบ]
             มือถือเครื่องนี้: กำลังลงทะเบียนอุปกรณ์… | ลงทะเบียนไม่สำเร็จ | ลงทะเบียนแล้ว | standalone
             FUNG Desktop ที่เชื่อถือ: rows name · chip · endpoint · (trash "เพิกถอนอุปกรณ์")
               chips: จับคู่แล้ว · ไม่ตอบสนอง · ถูกยกเลิก · ยังไม่จับคู่
               empty: ยังไม่ได้เชื่อม Desktop  [จับคู่กับ Desktop]
             ระดับคลาวด์ของ Desktop (read-only, only when known)
             รูปแบบหน้าจอ: ตามระบบ | สว่าง | มืด
             MCP บนมือถือ: toggle  "เปิดเฉพาะเครื่องนี้ · {bind}" | "ปิดอยู่ ไม่มีเครื่องมือเข้าถึงข้อมูล"
pairing sheet: เลือก Desktop (radio) · ที่อยู่ (ไม่บังคับ) · รหัสยืนยัน 6 หลัก · [ยืนยันและเชื่อมต่อ]
```

| Pairing result | Message |
| --- | --- |
| No desktops | ยังไม่พบ Desktop ที่ลงทะเบียนไว้กับบัญชีนี้ |
| List load fail | โหลดรายชื่อ Desktop ไม่สำเร็จ |
| This device not ready | อุปกรณ์นี้ยังลงทะเบียนไม่เสร็จ — รอสักครู่แล้วลองใหม่ |
| No code at desktop | ยังไม่มีรหัสจาก Desktop — กด 'จับคู่อุปกรณ์ใหม่' บนเครื่องนั้นก่อน |
| `wrong_code` | รหัสไม่ถูกต้อง ลองใหม่ |
| `locked` | ใส่รหัสผิดครบ 5 ครั้ง — สร้างรหัสใหม่บน Desktop |
| `expired` | รหัสหมดอายุ |
| other / exception | ยืนยันรหัสไม่สำเร็จ ลองใหม่ / เกิดข้อผิดพลาด ลองใหม่อีกครั้ง |

Confirm is disabled until a desktop is selected, the code has 6 digits, and this device id exists.
Revoke failure: "เพิกถอนไม่สำเร็จ / เพิกถอนอุปกรณ์บนคลาวด์ไม่สำเร็จ ลองใหม่อีกครั้ง".

### 6.6 Timeline (nested)

```text
ไทม์ไลน์ผู้พูด                                  [เรื่องเล่า] [ประมวลผล]
banner: ข้อมูลตัวอย่าง · ยังไม่มีเสียงจริง | ผลจาก FUNG Desktop · ตรวจสอบก่อนยืนยัน | โหมด standalone …
[ต้องมีเสียงจริงก่อนแยก | กำลังส่งงาน | แยกผู้พูด | ใช้ Desktop เพื่อแยก]
transport: (เล่น|หยุดชั่วคราว) (ย่อ) (ขยาย) 1x-8x     (simulated playhead, not audio)
ruler + lanes (speaker label tap = rename prompt "ชื่อผู้พูด"; clip tap selects)
inspector: [เปลี่ยนชื่อ] [แยกช่วง] [รวมผู้พูด] [ยืนยัน|ยืนยันแล้ว]
footnote: ป้ายผู้พูดเป็นการจัดกลุ่มเสียง ไม่ใช่การยืนยันตัวบุคคล · ต้นฉบับเสียงไม่ถูกแก้ไข
empty (no recordingId): ยังไม่มีเสียงสำหรับสร้างไทม์ไลน์  [เริ่มบันทึกเสียง]
```

Fixture data is shown until `queryTimeline` returns; native calls are skipped on fixture
data. Merge asks `confirm`; edits are saved as a new revision. Gap: diarize start has no
catch, so a failure is unhandled.

### 6.7 Story editor and Processing studio (nested from Timeline)

```text
เรื่องเล่า: [<] [ตัวเลือก (no handler)]  play (simulated) · undo/redo · clips
            inspector: [เอฟเฟกต์]->Processing  [แยก] [ตัดขอบ] [ย้าย] [ส่งออก manifest .json]
            banner ข้อมูลตัวอย่าง (preview) · note ต้นฉบับเสียงยังคงเดิม
ประมวลผลเสียง: tabs ถอดเสียง · ปรับข้อความ · เอฟเฟกต์ · เสียง Agent
  status: FUNG Desktop · ภายในเครือข่าย (พร้อมประมวลผล|ใช้งานได้แม้ไร้ Desktop); AI บนมือถือ tier
  ถอดเสียง: model list (Whisper Base/Small/Medium/Large/Turbo, uninstalled not selectable)
            start label: ต้องมีไฟล์จริงก่อนประมวลผล | ส่งงานเข้าคิวแล้ว | กำลังส่งงาน… |
                         เปิดในแอปเพื่อส่งงาน | ส่งงานไม่สำเร็จ · ลองใหม่ | เริ่มประมวลผล | เชื่อม Desktop เพื่อเริ่ม
            delegate (paired desktop + real recording): ถอดเสียงบน FUNG Desktop | …บนคลาวด์ผ่าน FUNG Desktop
            progress: รอคิว · กำลังถอดเสียง · หยุดชั่วคราว · เสร็จสิ้น · ล้มเหลว · ยกเลิกแล้ว (+ ☁ คลาวด์)
  ปรับข้อความ: original vs proposed [ปฏิเสธ] [ยืนยันการปรับ]  (proposal is a seed)
  เอฟเฟกต์: chip toggle bypass, X remove, [เพิ่มเอฟเฟกต์], [พรีเซ็ตของคุณ (no handler)]
  เสียง Agent: TTS provider select (empty: ยังไม่มี TTS provider — ตั้งค่าที่ Settings)
               การอนุญาต MCP toggle: เปิด · อนุญาตแล้ว | ปิด · default deny
```

### 6.8 RecordingPlayer and LiveWaveform

RecordingPlayer: canvas slider "ตำแหน่งเล่น", "ย้อน 10 วินาที", play/pause, "ไปข้างหน้า 10 วินาที".
States: "กำลังอ่านข้อมูลเสียง… a/b", "ยังอ่านรูปคลื่นเสียงไม่ได้", errors "ยังไม่มีส่วนเสียงที่เล่นได้",
"การเล่นเสียงใช้ได้ในแอปที่ติดตั้งบนเครื่อง". LiveWaveform is decorative (`aria-hidden`),
flat line when no level history.

## 7. Known gaps found while drawing these

1. Home mic says hold-to-talk, handles click only.
2. Notes filter chips, the detail sparkles button, the Story "ตัวเลือก" and "พรีเซ็ตของคุณ", and the Landing sample-audio button have no handler.
3. Timeline and Story ship fixture or seed data until the bridge answers.
4. Timeline and Graph have no bottom-nav slot.
5. Diarization start has no error handling.
6. Dashboard guard redirects with `window.location`, no message to the user.

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 1.0.0b | 2026-12-06 | beta | First full Landing, Web and Mobile wireframe set with state tables, from source. | working-tree | Claude |
