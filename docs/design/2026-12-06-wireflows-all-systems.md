---
version: "1.0.0b"
created_at: "2026-12-06,Claude"
last_update: "2026-12-06,Claude"
status: "beta"
superseded_by: null
attributes:
  domain: "product-ui"
  doc_type: "wireflow"
  scope: "Whole-system wireflows: Desktop, Settings, Product MCP, Pairing, Web, Mobile"
---

# FUNG wireflows — whole system

Mermaid wireflows tied to the screens in:
[Desktop surfaces](2026-12-06-wireframes-desktop-surfaces.md),
[Settings and MCP](2026-12-06-wireframes-settings-and-mcp.md) and
[Landing, Web and Mobile](2026-12-06-wireframes-mobile-web-landing.md).
The Desktop navigation graph and the 18 user flows remain in the
[flow contract](2026-10-16-desktop-navigation-and-flows.md); this document adds what that file
does not cover and links back instead of copying. Drawn from source on 2026-12-06.
Solid boxes exist in code. Dashed boxes are planned and not built. None of this is
acceptance evidence: native, device and provider runs are separate gates.

## 1. System map

```mermaid
flowchart LR
  subgraph clients["Where a person starts"]
    LP["Landing /"]
    WEB["Web Dashboard /app"]
    DESK["Desktop app (Tauri)"]
    MOB["Mobile app (Tauri Android/iOS)"]
    MCPC["MCP client (e.g. Codex)"]
  end
  subgraph device["This computer"]
    NAT["Native owner: capture, jobs, storage"]
    DB[("GenesisBlockDB via genesis_adapter")]
    API["Local API 127.0.0.1"]
    PMCP["Product MCP 127.0.0.1"]
    FW["FUNGWIRE (LAN, opt-in)"]
  end
  CLOUD[("Supabase: accounts, devices, pairing")]
  LP -->|เปิด FUNG| WEB
  WEB -->|sign in| CLOUD
  WEB -->|paste link| API
  DESK --> NAT
  NAT --> DB
  NAT --> API
  NAT --> PMCP
  NAT --> FW
  MCPC -->|Bearer grant| PMCP
  MOB -->|pair, delegate| FW
  MOB --> CLOUD
  DESK -->|device list, pairing| CLOUD
```

Persistence from every client goes through the native owner and the adapter. The web
client never writes the database; it reads and uploads through the local API link the
user pastes.

## 2. Boot and route decision

```mermaid
flowchart TD
  S["App start"] --> T{"Tauri runtime?"}
  T -->|yes| P{"surface param / platform"}
  P -->|mobile or ?surface=mobile| MA["MobileApp"]
  P -->|else| DA["Desktop App"]
  T -->|no| R{"Path"}
  R -->|/auth/callback| CB["AuthCallback"]
  R -->|/app?surface=mobile| MA2["MobileApp (needs Supabase)"]
  R -->|/app?surface=desktop| DA2["Desktop shell in browser, no native"]
  R -->|/app| AG["AuthGuard"]
  R -->|other| LP["Landing"]
  AG -->|loading| LS["LoadingScreen"]
  AG -->|unauthenticated| LP
  AG -->|authenticated| DASH["Dashboard"]
  CB -->|session ok| DASH
  CB -->|error| CBE["เข้าสู่ระบบไม่สำเร็จ + กลับหน้าแรก"]
  MA2 -.->|no Supabase config| CFG["Alert: ยังไม่ได้ตั้งค่า Supabase"]
```

## 3. Capture lifecycle (Desktop), standard and routed

The guard and stop rules are in the flow contract (section 3). This adds the routed path
and what follows a stop.

```mermaid
flowchart TD
  H["Home: เริ่มประชุม"] --> L["Live: ตั้งค่าบันทึก"]
  L --> ACK{"ติ๊กแจ้งผู้ร่วมประชุม?"}
  ACK -->|no| BLK["Start disabled"]
  ACK -->|yes| MODE{"เสียงที่บันทึก"}
  MODE -->|ไมค์ / เสียงระบบ / รายแอป ทดลอง| STD["เริ่มประชุม"]
  MODE -->|อุปกรณ์เฉพาะต่อแอป| RT["เลือก 1-2 เส้นทาง + ไมค์ที่เลือกได้"]
  RT --> VAL["ตรวจเส้นทาง"]
  VAL -->|fail| RTE["Route error: แก้แล้วตรวจใหม่"]
  RTE --> RT
  VAL -->|ok| RST["เริ่มบันทึก"]
  STD --> PL{"Review player closed?"}
  RST --> PL
  PL -->|no| PB["ปิดเครื่องเล่นเสียงก่อนเริ่มบันทึก"]
  PL -->|yes| REC["Recording: CaptureStrip visible on every surface"]
  REC -->|navigate away| NG["Navigation guard"]
  NG -->|อยู่หน้านี้| REC
  NG -->|อัดต่อและออก| REC
  NG -->|หยุดแล้วออก| STOP
  REC -->|หยุดบันทึก| STOP["Stopping / sealing"]
  STOP -->|inactive and not stopping| DONE{"Routed?"}
  STOP -->|error / uncertain| REC
  DONE -->|no| REV["Review: select recording"]
  DONE -->|yes| TQ["รอเริ่มถอดความ → กำลังถอดความ N%"]
  TQ -->|queued ok| REV2["Review opens on new recording, transcript loads"]
  TQ -->|queue failed| TQE["บันทึกเสียงแล้ว แต่ส่งงานถอดความเข้าคิวไม่สำเร็จ"]
  TQE --> REV2
```

## 4. Review, jobs and tasks

```mermaid
flowchart TD
  R["Review list"] -->|select row, after player close ack| D["Detail"]
  D --> TAB{"Tab"}
  TAB --> A["ฟังเสียง"]
  TAB --> T["บทถอดเสียง"]
  TAB --> S["สรุปและถาม"]
  TAB --> F["ไฟล์และเครื่องมือ"]
  D --> MI["ผู้ช่วยประชุมในเครื่อง"]
  A -->|เปิดเครื่องเล่น| PL["Paused → เล่น / seek / ปิดเครื่องเล่น"]
  T --> ED["เปลี่ยนชื่อผู้พูด / แก้ข้อความ → new revision"]
  S --> SS["สรุป"]
  S --> TK["งาน"]
  S --> AQ["ถามบันทึกนี้"]
  TK --> PR["AI เสนอ"]
  PR -->|ตรวจและยืนยัน| CT["ยืนยันแล้ว"]
  PR -->|ปฏิเสธ| RJ["Rejected"]
  CT -->|export| EX["Minute of Note .md / ตาราง .csv"]
  CT -->|dispatch enabled| DP["Zuri / Trello / Notion"]
  F --> J["export.render / summary.generate / transcript.retry / transcript.detailed / speakers.diarize"]
  J -->|job created at click: captured project+recording| JS["Job status notice"]
  JS -->|completed with artifact| ART["Files list refreshed"]
  JS -->|failed or unready| JE["Visible failure, no success claim"]
```

### 4.1 Task dispatch (Zuri)

```mermaid
sequenceDiagram
  actor U as User
  participant UI as TaskDispatchSection
  participant N as Native
  participant Z as Zuri (external)
  U->>UI: ตั้งค่า host, workspace, API key
  UI->>N: save_task_destination (key to credential store)
  U->>UI: ดูข้อมูลที่จะส่ง
  UI->>N: task_dispatch_preview
  N-->>UI: titles, assignee, due, evidence count only
  U->>UI: ตรวจกับ Zuri
  UI->>N: task_dispatch_dry_run
  N->>Z: dry-run request
  Z-->>N: accepted N / rejected + errors
  U->>UI: ส่งเข้า Zuri (only if valid)
  UI->>N: task_dispatch_commit
  N->>Z: commit
  Z-->>UI: created N | already exists, no duplicate
```

## 5. Import and local files

```mermaid
flowchart TD
  H["Home: นำเข้าเสียง / More: นำเข้าไฟล์"] --> NB{"Native bridge?"}
  NB -->|no| NU["เปิด FUNG Desktop เพื่อนำเข้า… (no job)"]
  NB -->|yes| PK["Native file picker"]
  PK -->|cancel| RV["Review, no job"]
  PK -->|picker or project error| PE["นำเข้าและถอดเสียงไม่สำเร็จ"]
  PK -->|file| JB["กำลังนำเข้าและถอดเสียงในเครื่อง…"]
  JB -->|done| OK["เสร็จแล้ว — เปิดบันทึกย้อนหลังเพื่อตรวจผล"]
  JB -->|cancelled| CN["งานนำเข้าถูกยกเลิก"]
  JB -->|no final report| UN["ยังไม่รายงานผลสุดท้าย — ตรวจสถานะจาก Desktop"]
  ST["Settings: นำเข้าจากลิงก์"] --> CS{"consent?"}
  CS -->|withheld| CA["อนุญาตให้ดึงสื่อจากอินเทอร์เน็ต"]
  CS -->|ok| UR["URL → ดึงและถอดเสียง"]
  UR --> JB
  ZM["Settings: นำเข้า Zoom"] --> ZC["เชื่อมต่อ Zoom (browser OAuth)"]
  ZC --> ZL["รายการ 30 วัน → นำเข้า"]
  ZL -->|ส่งเข้าคิวแล้ว| JB
```

## 6. Settings drawer navigation

```mermaid
flowchart LR
  O["Dock ตั้งค่า / บัญชี / Companion เปิดตั้งค่า"] --> G{"Capture active?"}
  G -->|yes| NG["Navigation guard"]
  NG -->|ผ่าน| S
  G -->|no| S["Settings drawer (tab: การเชื่อมต่อ)"]
  S --> A["การเชื่อมต่อ"]
  S --> B["บัญชีและสำรองข้อมูล"]
  S --> C["เสียงพูด (TTS)"]
  S --> D["ผู้ให้บริการคลาวด์"]
  S --> E["นำเข้าจากลิงก์"]
  S --> Z["นำเข้า Zoom"]
  S --> R["ระบบและประสิทธิภาพ"]
  S --> M["Product MCP"]
  S -->|Esc / ปิด / overlay| X["Close, focus back to opener"]
  R --> R1["แยกผู้พูด: add-on → โมเดล"]
  R --> R2["Local API → ลิงก์เว็บ / LAN QR"]
```

### 6.1 Speaker separation setup

```mermaid
flowchart TD
  A["การแยกเสียงผู้พูด: ยังไม่ได้เปิดใช้"] --> B{"blocker"}
  B -->|runtimeMissing / workerMissing| U["Show detail, no in-app fix"]
  B -->|dependenciesMissing| S1["ขั้น 1: เปิดใช้การแยกเสียงผู้พูด"]
  S1 --> IN["ดาวน์โหลด PyPI + ติดตั้ง (progress, ยกเลิก)"]
  IN -->|ok false| IE["ติดตั้งไม่สำเร็จ"]
  IN -->|ok| S2["ขั้น 2: ขอสิทธิ์โมเดลบน Hugging Face"]
  S2 --> TK["วาง token → ตรวจสอบและดาวน์โหลดโมเดล"]
  TK -->|fail| TE["ดาวน์โหลดโมเดลไม่สำเร็จ"]
  TK -->|ok| RD["พร้อมใช้ (ใช้ได้ออฟไลน์)"]
  RD -->|ลบ token| RD
  RD -->|ลบการแยกเสียงผู้พูด…| CF{"Confirm"}
  CF -->|ลบเฉพาะส่วนเสริม| A
  CF -->|ลบทั้งส่วนเสริมและโมเดล| A
  CF -->|ไม่ลบ| RD
```

The user enters their own Hugging Face token. Agents never enter one.

## 7. Backup and restore

```mermaid
flowchart TD
  B0["Settings → บัญชีและสำรองข้อมูล"] --> NB{"Native bridge?"}
  NB -->|no| W["Desktop only note"]
  NB -->|yes| FL["เลือกโฟลเดอร์ปลายทาง"]
  FL --> PH{"Recovery phrase"}
  PH -->|none| GEN["สร้างรหัสกู้คืนใหม่ → 24 words shown once"]
  GEN --> ACK["ฉันจดรหัสกู้คืนแล้ว"]
  ACK --> RUN["สำรองข้อมูลตอนนี้"]
  PH -->|have one| RUN
  RUN -->|omitted files / key not verified| WARN["Shown as error, not success"]
  RUN -->|ok| VER["Verified archive listed"]
  VER --> RS["เลือกไฟล์สำรอง + โฟลเดอร์กู้คืนว่าง + phrase + ติ๊กยืนยัน"]
  RS --> RR["กู้คืนสู่โฟลเดอร์ว่าง (never overwrites current data)"]
  RR -->|post-check fails| RF["ไม่รายงานว่ากู้คืนสำเร็จ"]
  RR -->|ok| RO["Copy in new folder"]
```

## 8. Product MCP

### 8.1 Operator flow (Settings → Product MCP)

```mermaid
flowchart TD
  A["Product MCP tab"] --> P["Port (49152-65535)"]
  P --> ST["เปิด MCP"]
  ST -->|running| EP["Endpoint http://127.0.0.1:port/mcp, LAN not exposed"]
  A --> GN["ชื่อ client"]
  GN --> SC["Pick scopes (none by default)"]
  SC --> PS{"อนุญาตทุกโปรเจกต์?"}
  PS -->|yes| WIDE["projectScope all"]
  PS -->|no, project selected| ONE["projectScope = [selected]"]
  PS -->|no, no project| NONE["projectScope = [] (cannot read project data)"]
  WIDE --> CR["ออก grant ใหม่"]
  ONE --> CR
  NONE --> CR
  CR --> TOK["Token shown once; copy to client secret store"]
  TOK -->|new grant / leave tab| GONE["Token gone, cannot be re-shown"]
  CR --> LST["Grant list"]
  LST -->|เพิกถอน| REV["เพิกถอนแล้ว (disabled row)"]
```

### 8.2 Client call sequence (shipped tools)

```mermaid
sequenceDiagram
  participant C as MCP client
  participant S as Product MCP (127.0.0.1)
  participant G as Grant store
  participant N as Native probes / adapter
  C->>S: initialize (Bearer token)
  S->>G: verify token, active, scopes
  G-->>S: grant + scopes + projects
  C->>S: tools/list
  S-->>C: only tools the grant's scopes allow
  C->>S: tools/call fung.recording.sources.list
  S->>G: need capture.control
  alt scope missing
    S-->>C: permission.denied
  else ok
    S->>N: probe mic, loopback, applications
    N-->>S: devices (failure becomes a closed issue code)
    S-->>C: sources with opaque ids, no PID, no title, no path
  end
  Note over S: every call writes an audit row without probe data
  C->>S: tools/call fung.job.list or fung.job.control
  S->>G: need workspace.read or job.control + project in scope
  S-->>C: result or permission.denied
```

### 8.3 Planned capture control (MCP-04) — not built

Drawn so the decisions have a picture. Do not implement before the owner answers the four
decisions in the [MCP-04 plan](../plans/2026-12-05-product-mcp-04-capture-control.md).

```mermaid
sequenceDiagram
  participant C as MCP client
  participant S as Product MCP
  participant UI as Desktop app (consent dialog)
  actor U as User
  participant N as Native capture owner
  C->>S: fung.capture.start (project, source ids)
  S->>UI: request in-app confirmation (decision 1, recommended)
  UI->>U: "{client} ขอเริ่มบันทึก" + sources + participant notice
  alt user allows
    U->>UI: อนุญาต
    UI->>N: start (must not overwrite saved capture preferences, decision 3)
    N-->>S: started + recording id
    S-->>C: status running
  else denied or timeout
    S-->>C: consent.denied, nothing recorded
  end
  C->>S: fung.capture.stop
  S->>N: stop flag
  N-->>S: recording id (sealing continues)
  S-->>C: stopping, poll status
```

Open questions drawn here: a separate read-only `capture.read` scope (decision 2),
third-party recording consent (decision 4), no pause/resume exists yet (#134).

## 9. Account, pairing and cross-device

### 9.1 Desktop pairing with Mobile

```mermaid
sequenceDiagram
  actor U as User
  participant D as Desktop (เชื่อมต่ออุปกรณ์)
  participant SB as Supabase
  participant M as Mobile (อุปกรณ์)
  U->>D: ลงชื่อเข้าใช้ (Google), request enrollment
  D->>SB: broker_enrollment_request
  U->>M: เข้าสู่ระบบด้วย Google
  M->>SB: register device
  U->>D: สร้างรหัสจับคู่
  D->>SB: broker_pairing_create (code, expiry)
  D-->>U: show code, เหลือ N วินาที, poll every 2 s
  U->>M: จับคู่กับ Desktop → select desktop, enter 6 digits
  M->>SB: confirm_pairing
  alt correct
    SB-->>D: confirmed
    D-->>U: เชื่อมต่อ {peer} สำเร็จ
  else wrong_code
    M-->>U: รหัสไม่ถูกต้อง ลองใหม่
  else 5 wrong
    M-->>U: ใส่รหัสผิดครบ 5 ครั้ง — สร้างรหัสใหม่บน Desktop
  else expired
    M-->>U: รหัสหมดอายุ
  end
  Note over D,M: viewing a device never grants trust; denied or revoked stays fail-closed
```

### 9.2 Web recorder to Desktop transcript

```mermaid
flowchart TD
  W0["Dashboard: เริ่มอัด"] -->|MediaRecorder + IndexedDB| W1["หยุดและบันทึก → local row"]
  W1 --> LK{"desktop link set in ไฟล์ล่าสุด?"}
  LK -->|no| H["ปุ่ม ถอดเสียงที่ desktop disabled + hint"]
  H --> SET["Desktop: Settings › ระบบและประสิทธิภาพ › Start local API › แสดงลิงก์เชื่อมต่อเว็บ"]
  SET --> PASTE["วางลิงก์ http://127.0.0.1:PORT/#TOKEN → เชื่อมต่อ"]
  PASTE --> LK
  LK -->|yes| UP["ถอดเสียงที่ desktop → กำลังส่งไฟล์"]
  UP --> RUN["desktop กำลังถอดเสียง… N%"]
  RUN -->|done| DN["ถอดเสียงแล้ว · N ช่วง"]
  RUN -->|failed| FL["ถอดเสียงที่ desktop ไม่สำเร็จ + ส่งใหม่"]
  RUN -->|desktop link lost| OFF["ส่งไป desktop แล้ว — เชื่อมต่ออีกครั้งเพื่อดู transcript"]
```

### 9.3 Mobile navigation and capture

```mermaid
flowchart TD
  HM["หน้าหลัก"] --> VC["พูด: Capture"]
  HM --> FL["ไฟล์"]
  HM --> NT["โน้ต"]
  HM --> DV["อุปกรณ์"]
  NT -->|กราฟ icon| GR["Graph (nested)"]
  NT -->|เปิดไทม์ไลน์ที่เกี่ยวข้อง| TL["Timeline (nested)"]
  VC -->|completed → ไทม์ไลน์| TL
  TL --> SE["เรื่องเล่า (Story editor)"]
  TL --> PS["ประมวลผล (Processing studio)"]
  SE -->|เอฟเฟกต์| PS
  DV --> PR["จับคู่กับ Desktop"]
  PS -->|delegate| DK["FUNG Desktop via FUNGWIRE"]
```

```mermaid
stateDiagram-v2
  [*] --> idle
  idle --> preparing: เริ่มบันทึก
  preparing --> recording: native or web backend acquired
  preparing --> recovery_required: start failed (permission, native-start)
  recording --> paused: หยุดชั่วคราว
  paused --> recording: เล่นต่อ
  recording --> finalizing: หยุดและบันทึก
  paused --> finalizing: หยุดและบันทึก
  finalizing --> completed: sealed
  finalizing --> recovery_required: native-stop failure
  completed --> preparing: อัดไฟล์ใหม่
  recovery_required --> preparing: แตะเริ่มบันทึก (rejoin session)
```

Backend order for `preparing`: native capture → native recorder → web `getUserMedia`.
Save is automatic at `finalizing`; sealed segments stay on the device if finalizing fails.

### 9.4 Timeline speaker review

```mermaid
flowchart TD
  T0["ไทม์ไลน์ผู้พูด"] --> DT{"data source"}
  DT -->|fixture| FX["ข้อมูลตัวอย่าง · ยังไม่มีเสียงจริง (native edits skipped)"]
  DT -->|real, no desktop| SA["โหมด standalone: rename / split / merge / confirm on device"]
  DT -->|real, paired desktop| DZ["แยกผู้พูด → job on Desktop → ผลจาก FUNG Desktop · ตรวจสอบก่อนยืนยัน"]
  SA --> CF["ยืนยัน per turn"]
  DZ --> CF
  SA -->|รวมผู้พูด| MG["confirm → new revision"]
  CF --> FN["ป้ายผู้พูดเป็นการจัดกลุ่มเสียง ไม่ใช่การยืนยันตัวบุคคล"]
```

## 10. Meeting intelligence and local agent

```mermaid
flowchart TD
  R["Review detail"] --> MI["ผู้ช่วยประชุมในเครื่อง"]
  MI --> V{"Owner vault"}
  V -->|none| PV["สร้าง owner vault"]
  PV --> UL
  V -->|locked| UL["ปลดล็อก vault"]
  V -->|unlocked in this panel| OK
  UL --> OK["Unlocked"]
  OK --> KC["Collections: create, select, import TXT/MD/PDF"]
  OK --> PP["People: roster, profiles, propose speaker link"]
  PP -->|ยืนยัน| LKC["Speaker link confirmed"]
  PP -->|ปฏิเสธ / ปิดรายการเก่า / ถอนการเชื่อม| LKX["Closed"]
  OK --> MD["โหมด: สังเกต transcript | สร้างร่างส่วนตัว"]
  MD -->|draft mode ready| ASK["ถามจากหลักฐาน"]
  ASK --> DR["ร่างส่วนตัว + citations"]
  DR -->|no verifiable citation| BL["Blocked: no preview"]
  DR -->|citations ok| PVW["ตัวอย่างในเครื่อง"]
  PVW -->|อนุมัติเฉพาะตัวอย่างในเครื่อง| LA["Local approval only: ยังไม่มีการส่งออก"]
  MD -->|เพิกถอนสิทธิ์ / พัก / หยุด| STP["Agent stopped"]
```

External rows (Meet join, media receive, message/link/file send) are fixed at "ยังไม่พร้อม" in
this build. A local approval is not a provider receipt.

## 11. Recovery and closing

```mermaid
flowchart TD
  LCH["App launch"] --> SC{"Interrupted recordings?"}
  SC -->|scan fails or none| NONE["No banner (silent)"]
  SC -->|found| BN["พบการบันทึกที่ไม่ได้ปิดอย่างถูกต้อง N รายการ"]
  BN -->|กู้คืน| RC["กำลังกู้คืน..."]
  RC -->|ok| OKR["กู้คืนข้อมูลที่ตรวจสอบแล้ว N แหล่งเสียง → Review refreshes"]
  RC -->|fail| ERR["กู้คืนไม่สำเร็จ: …"]
  CL["ปิดแอป"] --> GD{"Capture active?"}
  GD -->|yes| NG["Navigation guard"]
  GD -->|no| JB{"Job running?"}
  NG -->|หยุดแล้วออก| JB
  JB -->|no| EXIT["Close"]
  JB -->|yes| CN["ClosingNotice: รอ{job} / ปิดทันที"]
  CN -->|job ends| EXIT
  CN -->|ปิดทันที| EXIT
```

## 12. Coverage versus the older flow contract

| Area | Where it is drawn |
| --- | --- |
| Shell, surfaces, dock, 18 UF rows | [flow contract](2026-10-16-desktop-navigation-and-flows.md) |
| Capture incl. routed mode and post-stop pipeline | section 3 |
| Review jobs, tasks, dispatch | sections 4, 4.1 |
| Import, link import, Zoom | section 5 |
| Settings tabs, diarization setup, backup | sections 6, 6.1, 7 |
| Product MCP (shipped and planned) | section 8 |
| Pairing, web recorder, mobile | section 9 |
| Meeting intelligence | section 10 |
| Recovery and closing | section 11 |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 1.0.0b | 2026-12-06 | beta | First whole-system wireflow set, including routed capture, Product MCP, pairing, Web and Mobile. | working-tree | Claude |
