---
version: "0.1.0"
created_at: "2026-12-08,Claude"
last_update: "2026-12-08,Claude"
status: "candidate"
superseded_by: null
attributes:
  domain: "desktop-ui"
  doc_type: "wireframe"
  scope: "Speech-model download card (Settings, runtime tab) and Google Meet link on the live-meeting start surface; wireframes, wireflows, open questions"
---

# FUNG wireframes and wireflows — model download card and Meet link

Structural wireframes in the notation of the
[Settings wireframes](2026-12-06-wireframes-settings-and-mcp.md),
[Desktop surfaces](2026-12-06-wireframes-desktop-surfaces.md) and
[wireflows](2026-12-06-wireflows-all-systems.md). Thai strings are quoted as they
appear in code. Not a visual mock and not acceptance evidence: no native run, no
download and no test run was made for this document.

Marking used throughout:

| Mark | Meaning |
| --- | --- |
| **[built]** | Present in the source read on 2026-12-08 |
| **[proposed]** | Design recommendation; not in code; needs owner or lead agreement |
| **[not built]** | Named in a spec or by the owner, absent from the code read |

Sources read: `wt-dlcode` `src/components/AsrModelPanel.tsx`, `AsrModelPanel.css`,
`DiarizationSetupPanel.tsx`, `src/lib/asrModels.ts`, the `AsrModel*` part of
`src/tauri.ts`, `src-tauri/src/asr_model_download.rs` lines 20-234 plus a grep of
function names and tests, grep of `asr_model_setup.rs`; `wt-meet` `src/lib/meetLink.ts`,
the Meet-link parts of `LiveWorkspace.tsx` and `LiveMeetingPanel.tsx` (grep with context,
not the whole files), grep of `live_meeting.rs`; both specs in `wt-dl/docs/specs`
(status `candidate`); design-system token names and `qa/CONTRAST_REPORT.md`.
See section 9 for what was not read.

## 1. Model card — frame and placement [built]

Settings drawer › tab `runtime` ("ระบบและประสิทธิภาพ"). Order in the tab:
`AsrModelPanel`, then `DiarizationSetupPanel`, then local API. The panel renders
nothing while the status is unread or when there is no native bridge (no loading
or "desktop only" line; see gap G1).

```text
+- section aria-label "โมเดลถอดเสียง" ---------------------------------+
| h3  โมเดลถอดเสียง                                                    |
| lede โมเดลที่ไม่ได้มาพร้อมตัวติดตั้งดาวน์โหลดได้จากที่นี่               |
|      แอปจะไม่ดาวน์โหลดเองโดยไม่ได้กดยืนยัน                             |
| +- row: Whisper large-v3-turbo ------------------- [state badge] --+ |
| | ใช้สำหรับ: นำเข้าไฟล์เสียง และประชุมสดที่ไม่ใช่ภาษาไทย               | |
| | ขนาดดาวน์โหลด 1.5 GB · ไฟล์ 5 ไฟล์                                | |
| | (state area: actions | confirm group | progress)                  | |
| +------------------------------------------------------------------+ |
| +- row: OpenThai Edge ---------------------------- [state badge] --+ |
| | ใช้สำหรับ: ประชุมสดภาษาไทย                                         | |
| | ขนาดดาวน์โหลด 135 MB · ไฟล์ 7 ไฟล์                                | |
| +------------------------------------------------------------------+ |
| (role=alert) one error line for the whole panel                      |
+----------------------------------------------------------------------+
```

Sizes are computed here from the catalogue byte counts through `formatBytes`
(1,621,665,983 bytes and 141,362,132 bytes); they were not seen rendered.

Tokens in code: card `--fung-bg-surface`, `--fung-border-subtle`, radius 18px; row
`--fung-bg-inset`, radius 14px; text `--fung-text-primary` / notes
`--fung-text-secondary` 12px; badge `--fung-bg-surface` + `--fung-text-secondary`
(same for every state); primary button `--fung-action-primary-bg/-fg`; other buttons
`--fung-action-secondary-bg` + `--fung-text-secondary`; focus ring 2px `--fung-focus`,
offset 2px; error `--fung-state-danger-fg`.

## 2. Model card — states

The code has three stored states (`notInstalled`, `ready`, `unpinned`) plus a
transient `downloading` flag. `failed`, `verifying` and `removing` from the spec
(section 4.1) are **not** separate states in the UI today.

| State | Badge [built] | Actions [built] | Badge token pair [proposed] |
| --- | --- | --- | --- |
| Not installed | ยังไม่ได้ติดตั้ง | [ดาวน์โหลด] (hidden while any model downloads) | `state-inactive-fg/bg` |
| Confirm | ยังไม่ได้ติดตั้ง | [ยืนยันดาวน์โหลด] [ไม่ดาวน์โหลด] | `state-inactive-fg/bg` |
| Downloading | กำลังดาวน์โหลด | progress bar, [ยกเลิก] | `state-pending-fg/bg` |
| Ready | ติดตั้งแล้ว | [ลบโมเดลที่ดาวน์โหลด] | `state-local-fg/bg` |
| Failed | ยังไม่ได้ติดตั้ง (no failed badge) | [ดาวน์โหลด] + panel error line | `state-danger-fg/bg` |
| Unpinned | ยังไม่พร้อมให้ดาวน์โหลดในแอป | none; size line hidden | `state-inactive-fg/bg` |
| Removing | none (row jumps to not installed) | none | `state-pending-fg/bg` |

### 2.1 Not installed [built]

```text
| OpenThai Edge                                   [ยังไม่ได้ติดตั้ง] |
| ใช้สำหรับ: ประชุมสดภาษาไทย                                        |
| ขนาดดาวน์โหลด 135 MB · ไฟล์ 7 ไฟล์                               |
| [ดาวน์โหลด]                                                      |
```

### 2.2 Confirm with licence text [built] — wording is **DRAFT**

Inline group inside the row (`role="group"`, `aria-label="ยืนยันการดาวน์โหลด OpenThai Edge"`),
not a modal. It replaces the action row until answered.

```text
| OpenThai Edge                                   [ยังไม่ได้ติดตั้ง] |
| ใช้สำหรับ: ...   ขนาดดาวน์โหลด ...                                |
| +- group: ยืนยันการดาวน์โหลด OpenThai Edge ---------------------+ |
| | P1 what is fetched (file names, size, host, privacy, hash)    | |
| | P2 per-model licence note                                     | |
| | P3 acknowledgement sentence                                   | |
| | [ยืนยันดาวน์โหลด]  [ไม่ดาวน์โหลด]                              | |
| +---------------------------------------------------------------+ |
```

**DRAFT copy, quoted from `AsrModelPanel.tsx`.** The code comment says it was written
by an agent on 2026-12-08 and is not approved until the owner approves it (spec Q3).

- P1: "จะดาวน์โหลด {file names} ({size}) ครั้งเดียวจาก Hugging Face ข้อมูลการประชุมและเสียงของคุณไม่ถูกส่งออก ไฟล์จะถูกตรวจค่า SHA-256 และลบทิ้งถ้าไม่ตรง ใบอนุญาตของโมเดล: {licenceName}"
- P2 `openthai-edge`: "OpenThai Edge ใช้ได้ฟรีสำหรับกลุ่มธุรกิจที่มีรายได้รวมไม่เกิน 10 ล้านดอลลาร์สหรัฐต่อปี หากองค์กรของคุณใหญ่กว่านี้ ต้องซื้อ Enterprise License จากผู้พัฒนา (iApp, sale@iapp.co.th) ก่อนใช้งาน ไฟล์ LICENSE และ NOTICE จะถูกเก็บไว้คู่กับโมเดล"
- P2 `large-v3-turbo`: "Whisper large-v3-turbo เป็นโมเดลของ OpenAI ภายใต้ใบอนุญาต MIT ไฟล์ที่ดาวน์โหลดเป็นการแปลงรูปแบบโดยบุคคลที่สาม"
- P3: "การกดยืนยันหมายความว่าคุณรับทราบเงื่อนไขใบอนุญาตของโมเดลข้างต้น"

`licenceName` values in the catalogue: "OpenThai Community License 1.0" and
"MIT (CTranslate2 conversion of openai/whisper-large-v3-turbo)". A `licenceUrl` is
in the catalogue but is not shown in the UI (gap G6).

### 2.3 Downloading [built]

```text
| OpenThai Edge                                    [กำลังดาวน์โหลด] |
| ใช้สำหรับ: ...   ขนาดดาวน์โหลด ...                                |
| [==============>               ]   <progress max=100>            |
| [ยกเลิก]                                                         |
```

`<progress aria-label="ความคืบหน้า OpenThai Edge">`, value floored 0-100. No text
of bytes, files or percent is shown (gap G2). One download at a time: the other
row loses its [ดาวน์โหลด] button; a second start is refused with
"กำลังดาวน์โหลดโมเดลอื่นอยู่". Cancel keeps the partial file and shows no error.

[proposed] text under the bar, reusing the sibling card's pattern:
"กำลังดาวน์โหลด {done} จาก {total} · ไฟล์ {n}/{m}", and "กำลังตรวจสอบไฟล์…" for the
spec's `verifying` step.

### 2.4 Interrupted and resume

[built] Rust keeps `<file>.partial` on cancel and on network loss, and the next
attempt resumes with a range request (restarts the file if the server ignores the
range). In the UI the row simply returns to "ยังไม่ได้ติดตั้ง" with [ดาวน์โหลด];
pressing it shows the confirm group again, then continues from the partial file.
Nothing tells the user that part of the model is already on disk (gap G3).

```text
[proposed]
| OpenThai Edge                               [ดาวน์โหลดค้างไว้]    |
| ดาวน์โหลดไว้แล้วบางส่วน กดดาวน์โหลดต่อได้โดยไม่เริ่มใหม่            |
| [ดาวน์โหลดต่อ]  [ลบไฟล์ที่ค้าง]                                    |
```

The proposed strings are placeholders for the owner, not code strings. It needs a
"partial present" field from native, which the status payload does not carry today.

### 2.5 Ready and remove [built]

```text
| OpenThai Edge                                       [ติดตั้งแล้ว] |
| ใช้สำหรับ: ...   ขนาดดาวน์โหลด ...                                |
| [ลบโมเดลที่ดาวน์โหลด]                                             |
```

Remove runs at once with no confirmation and no "removing" state (gap G4). Native
refuses while a download runs: "กำลังดาวน์โหลดอยู่ ยกเลิกก่อนแล้วค่อยลบ". Unknown id:
"ไม่รู้จักโมเดลนี้". [proposed] confirm in the row, mirroring the sibling card
("…ลบ?" then [ลบ] [ไม่ลบ]), danger action in `--fung-action-danger-bg/-fg`.

### 2.6 Failed [built copy, proposed placement]

Today: one `role="alert"` line at the bottom of the panel, not tied to a row, kept
until the next download or remove. Plain-language text comes from native and
contains no path or URL:

| Code | Text shown |
| --- | --- |
| `network` | การดาวน์โหลดสะดุด ลองใหม่ได้ ระบบจะดาวน์โหลดต่อจากที่ค้างไว้ |
| `integrity` | ไฟล์ที่ได้ไม่ตรงกับค่าตรวจสอบ จึงลบทิ้งและไม่นำมาใช้ |
| `insufficient_disk` | พื้นที่ดิสก์ไม่พอ ต้องการประมาณ {n} MB แต่เหลือ {m} MB |
| `host_not_allowed` | แหล่งดาวน์โหลดไม่อยู่ในรายการที่อนุญาต จึงไม่ได้ดาวน์โหลด |
| `io` | เขียนไฟล์ไม่สำเร็จ ตรวจสอบพื้นที่และสิทธิ์ของโฟลเดอร์ |
| `not_pinned` | โมเดลนี้ยังไม่พร้อมให้ดาวน์โหลดในแอป (ยังไม่ได้ระบุไฟล์และค่าตรวจสอบ) |
| `cancelled` | not shown as an error |
| fallback | detail, else the code, else "ดาวน์โหลดไม่สำเร็จ" |

A failed command call (not a finished event) shows `String(err)`, which may be a
raw message (gap G5).

```text
[proposed] error inside the failed row
| OpenThai Edge                               [ดาวน์โหลดไม่สำเร็จ]  |
| (!) การดาวน์โหลดสะดุด ลองใหม่ได้ ระบบจะดาวน์โหลดต่อจากที่ค้างไว้     |
| [ลองอีกครั้ง]                                                     |
```

### 2.7 Unpinned [built, not reachable with the current catalogue]

```text
| {model name}                      [ยังไม่พร้อมให้ดาวน์โหลดในแอป] |
| ใช้สำหรับ: ...                                                    |
```

No size line and no button. Both catalogue models have pinned files today, so this
appears only if a future entry ships without files.

### 2.8 Keyboard, focus and accessibility

| Item | Today [built] | Recommendation [proposed] |
| --- | --- | --- |
| Tab order | Drawer tabs → per row: action buttons in DOM order (confirm: [ยืนยันดาวน์โหลด] then [ไม่ดาวน์โหลด]; downloading: [ยกเลิก]) → next row → sibling card | Keep |
| Focus after [ดาวน์โหลด] | The button unmounts; focus is not moved | Move focus to the confirm group heading or to [ไม่ดาวน์โหลด] (safe default) |
| Focus after confirm / cancel / remove | Button unmounts; focus not managed | Return focus to the row's next action button |
| Esc | Closes the whole drawer | Inside the confirm group, Esc = [ไม่ดาวน์โหลด] first |
| Roles | `section[aria-label]`, `h3`, confirm `role=group` + label, `progress[aria-label]`, error `role=alert` | Add `role=status` (polite) for "started", "installed", "removed", "cancelled" |
| Badge | Text only, same colour in all states | State colour is an addition; the text stays the carrier of meaning |
| Contrast | `text-secondary` on `bg-surface` 7.10:1 light / 10.00:1 dark; `action-primary-fg/bg` 6.26:1 / 10.57:1; focus on surface 6.58:1 / 9.32:1 (CONTRAST_REPORT) | Proposed `state-*` pairs all pass 4.5:1 in the report |
| Not measured | `text-secondary` on `bg-inset` (row notes) and on `action-secondary-bg` (secondary button label) are not in the report | Measure, or use `action-secondary-fg` on secondary buttons |
| Disabled | 0.6 opacity; not covered by the report | Do not rely on it for essential text |
| Target size | `min-height: 34px` | Check against the design system's target-size rule (not read here) |

## 3. Meet link on the live start surface

Live › tab "ตั้งค่าบันทึก". The field is rendered only when the source is
"เสียงระบบ" or "เลือกรายแอป (ทดลอง)". With "ไมค์อย่างเดียว" or "อุปกรณ์เฉพาะต่อแอป" it is
hidden and any typed value is ignored at start. [built]

```text
[x] ฉันจะแจ้งผู้ร่วมประชุมก่อนบันทึกเสียง
เสียงที่บันทึก: ( ไมค์อย่างเดียว | [เสียงระบบ] | เลือกรายแอป (ทดลอง) | อุปกรณ์เฉพาะต่อแอป )
อุปกรณ์ไมโครโฟน [ ▾]   อุปกรณ์เสียงระบบ [ ▾]
ลิงก์ Google Meet (ไม่บังคับ)
[ meet.google.com/abc-defg-hij                               ]
 helper / error line
ภาษา [ ▾]   รูปแบบ transcript สด [ ▾]
[● เริ่มประชุม]
```

| State | Input | Line under the field [built] | Start button |
| --- | --- | --- | --- |
| Empty | placeholder "meet.google.com/abc-defg-hij" | muted: "ใช้ระบุที่มาของการบันทึกเท่านั้น FUNG ไม่เข้าร่วมและไม่เชื่อมต่อกับลิงก์นี้" | enabled (other rules apply) |
| Valid | e.g. `https://meet.google.com/abc-defg-hij?authuser=0` | same muted helper; no "valid" mark | enabled; stored as `https://meet.google.com/abc-defg-hij` |
| Invalid | any other text | error: "ลิงก์ไม่ถูกต้อง — ต้องเป็นรูปแบบ meet.google.com/xxx-xxxx-xxx", `aria-invalid=true` | disabled |
| Busy | disabled while capture is busy | unchanged | disabled |

Shape rule [built]: optional `https://` only; host exactly `meet.google.com`; one
path part of lowercase `xxx-xxxx-xxx`; query and fragment dropped; surrounding
spaces trimmed. Rejected: `http://`, other hosts, ports, credentials, extra path
parts, uppercase codes, `meet.google.com/new`, lookup links. Native repeats the
check and rejects a bad link before capture starts. Nothing contacts the link.

### 3.1 Active badge and channel labels in the transcript [built]

Tab "ข้อความ N", above the feed, plain muted text (`data-testid="live-meet-badge"`):

```text
Google Meet · https://meet.google.com/abc-defg-hij
+- feed -----------------------------------------------------------+
| 00:12 · Meet (เสียงระบบ)                              ไม่ระบุชื่อ |
| สวัสดีครับ เริ่มกันเลยนะครับ                                      |
| 00:15 · คุณ                                           ไม่ระบุชื่อ |
| ได้ครับ                                                          |
+------------------------------------------------------------------+
```

| Channel | With Meet link | Without Meet link |
| --- | --- | --- |
| `system` | Meet (เสียงระบบ) | เสียงระบบ |
| `mic` | คุณ | ไมโครโฟน |
| `file` | ไฟล์ | ไฟล์ |
| other | เสียงที่บันทึกไว้ | เสียงที่บันทึกไว้ |

The labels name the capture channel, never a person. The second item on the meta
line is the speaker field, or "ไม่ระบุชื่อ". Everyone on the call shares the system
channel (spec section 5).

[proposed] Draw the badge as a pill ("Google Meet" in `--fung-bg-inset` +
`--fung-text-secondary`, link text after it, truncated in the middle with the full
value in `title`), and add one caveat line the first time labels appear:
channel labels are not people. Wording belongs to the owner.

### 3.2 Keyboard, focus and accessibility

| Item | Today [built] | Recommendation [proposed] |
| --- | --- | --- |
| Tab order | acknowledgement checkbox → source tabs → refresh → device selects → Meet link → language → transcript profile → [● เริ่มประชุม] (order from the 2026-12-06 wireframe plus the field position in code) | Keep |
| Label | Wrapped `<label>` with visible "ลิงก์ Google Meet (ไม่บังคับ)" and `aria-label="ลิงก์ Google Meet"` | Drop the `aria-label` or make it equal the visible text, so "ไม่บังคับ" is announced |
| Error link | `aria-invalid` only; the message is a sibling `<small>` | `aria-describedby` to the helper/error line; announce the error with `role=alert` on blur, not on each keystroke |
| Validation timing | Every keystroke, so a half-typed link shows the error | Show the error after blur or after paste; keep Start disabled meanwhile |
| Why Start is disabled | No reason line names the link | Add the link to the existing disabled-reason list |
| Enter in the field | No handler seen | Enter must not start capture |
| Badge | `<p>`, not announced when it appears | Fine as static text; the move to the transcript tab is the announcement |
| Channel label | Text, no colour or icon | Keep text as the carrier; do not colour-code alone |
| Contrast | Helper is `live-workspace__muted`, error `live-workspace__error`; their tokens were not read | Use `text-secondary` and `state-danger-fg` on `state-danger-bg` (5.30:1 / 7.28:1) |
| Input mode | `type=text`, `inputMode=url` | Add `autocomplete=off`, `spellcheck=false`, as the sibling token field does |

## 4. Wireflow (a) — first Thai live meeting when OpenThai Edge is missing

```mermaid
flowchart TD
  H["Home: เริ่มประชุม"] --> L["Live: ตั้งค่าบันทึก, ภาษา ไทย"]
  L --> M{"OpenThai Edge installed?"}
  M -->|yes| ST["● เริ่มประชุม"]
  M -->|no| NB["In-app prompt: model name, size, link to Settings (not built)"]:::planned
  NB -.-> SET
  L -->|user opens ตั้งค่า by hand| SET["Settings › ระบบและประสิทธิภาพ › โมเดลถอดเสียง"]
  SET --> ROW["Row OpenThai Edge: ยังไม่ได้ติดตั้ง"]
  ROW -->|ดาวน์โหลด| CF["Confirm group: files, size, host, licence note (DRAFT), acknowledgement"]
  CF -->|ไม่ดาวน์โหลด| ROW
  CF -->|ยืนยันดาวน์โหลด| DISK{"Free disk ≥ size + 256 MB?"}
  DISK -->|no| E1["Alert: พื้นที่ดิสก์ไม่พอ …"]
  E1 --> ROW
  DISK -->|yes| DL["กำลังดาวน์โหลด + progress bar + ยกเลิก"]
  DL -->|each file: size and SHA-256 match| RDY["ติดตั้งแล้ว"]
  DL -->|mismatch| E2["Alert: ไฟล์ที่ได้ไม่ตรงกับค่าตรวจสอบ …"]
  E2 --> ROW
  RDY -->|close drawer: Esc / X / overlay| L
  RDY -.-> BK["Button: กลับไปเริ่มประชุม (not built)"]:::planned
  BK -.-> L
  L --> ST
  classDef planned stroke-dasharray: 5 5
```

Notes. The drawer returns focus to its opener on close [built, per the 2026-12-06
wireframe], so the user lands back on Live. What Live does today when the Thai
model is absent at start (error text, engine fallback) was not read; the spec
requires a card and no silent switch of engine (section 7). `downloaded_model_dir`
has no caller in the files grepped, so whether a downloaded model is picked up at
start in this worktree is unverified.

## 5. Wireflow (b) — interrupted download and resume

```mermaid
flowchart TD
  DL["กำลังดาวน์โหลด"] -->|ยกเลิก| C["Partial file kept · no error shown"]
  DL -->|network loss| N["Alert: การดาวน์โหลดสะดุด ลองใหม่ได้ ระบบจะดาวน์โหลดต่อจากที่ค้างไว้"]
  DL -->|app closed mid-download| X["Partial file on disk (behaviour on next launch not read)"]
  C --> ROW["Row: ยังไม่ได้ติดตั้ง + ดาวน์โหลด"]
  N --> ROW
  X --> ROW
  ROW -.-> PB["Badge ดาวน์โหลดค้างไว้ + ดาวน์โหลดต่อ (not built)"]:::planned
  ROW -->|ดาวน์โหลด| CF["Confirm group again"]
  CF -->|ยืนยันดาวน์โหลด| RS{"Partial file present and server honours range?"}
  RS -->|yes| CONT["Continues from the partial file"]
  RS -->|server ignores range| RE["Restarts that file"]
  RS -->|partial longer than expected| RE
  CONT --> V{"Size and SHA-256 match?"}
  RE --> V
  V -->|yes| RDY["ติดตั้งแล้ว"]
  V -->|no| E["Alert: ไฟล์ที่ได้ไม่ตรงกับค่าตรวจสอบ … (file deleted)"]
  E --> ROW
  ROW -->|ready model only: ลบโมเดลที่ดาวน์โหลด| RM["Deletes the model and any partial file"]
  classDef planned stroke-dasharray: 5 5
```

The progress bar after resume starts from the event values native sends; whether
it starts at the resumed offset or at zero was not checked.

## 6. Wireflow (c) — paste Meet link, start, stop, export header

```mermaid
flowchart TD
  L["Live: ตั้งค่าบันทึก"] --> SRC{"เสียงที่บันทึก"}
  SRC -->|ไมค์อย่างเดียว / อุปกรณ์เฉพาะต่อแอป| NF["No Meet field; link ignored"]
  SRC -->|เสียงระบบ / เลือกรายแอป| F["Field: ลิงก์ Google Meet (ไม่บังคับ)"]
  F -->|empty| OK["Start allowed, no badge, default labels"]
  F -->|paste| P{"Shape meet.google.com/xxx-xxxx-xxx?"}
  P -->|no| INV["Error line + Start disabled"]
  INV --> F
  P -->|yes| ACK{"ติ๊กแจ้งผู้ร่วมประชุม?"}
  ACK -->|no| BLK["Start disabled"]
  ACK -->|yes| ST["● เริ่มประชุม"]
  ST --> NAT{"Native re-checks the link"}
  NAT -->|bad| ERR["Start refused before capture; form kept"]
  NAT -->|ok| REC["Recording · link written with the session · tab ข้อความ opens"]
  REC --> BADGE["Google Meet · url  ·  labels Meet (เสียงระบบ) / คุณ"]
  BADGE -->|หยุดบันทึก| STOP["Stopping / sealing"]
  STOP --> REV["Review: recording"]
  REV -.-> RL["Badge and Meet labels in Review (not built / not verified)"]:::planned
  REV --> EXP["Export"]
  EXP -.-> HDR["Export header: Meet link + date (not built)"]:::planned
  BADGE -.-> SCR["Speaker names from a screen recording, hint badge (not built; spec section 9, later phase)"]:::planned
  classDef planned stroke-dasharray: 5 5
```

Not built in this slice and not to be drawn as shipped: the link in the export
header (spec section 2 and acceptance criteria ask for it; no export code refers
to the link in the files grepped), speaker names from a screen recording, bot
join, Meet chat, Google sign-in, automatic link fill from a browser tab, and a
system-audio preflight message specific to Meet.

## 7. Gaps found while drawing (for the lead, not decisions)

| # | Gap | Where |
| --- | --- | --- |
| G1 | Model panel renders nothing while loading or without native; the sibling shows "กำลังตรวจสอบ…" | 1 |
| G2 | Progress has a bar only: no bytes, file count or verifying text | 2.3 |
| G3 | A partial download is invisible; resume needs the full confirm again | 2.4 |
| G4 | Remove of a 1.5 GB model has no confirmation; the sibling card confirms | 2.5 |
| G5 | Error is panel-wide, not per row; command failures show a raw string | 2.6 |
| G6 | Licence URL exists in the catalogue but is not offered in the confirm group | 2.2 |
| G7 | Spec asks for file names, hosts, sizes and licences; the confirm text gives one total size and "Hugging Face", not per-file sizes | 2.2 |
| G8 | Meet field validates on each keystroke and Start gives no reason for being disabled | 3.2 |
| G9 | Meet labels depend on in-memory state of the live screen; after a reload or in Review the default labels may return (not verified) | 3.1 |
| G10 | Spec's `failed` / `verifying` / `removing` states and the uninstall offer have no UI | 2 |

## 8. Open design questions for the owner

1. **Consent and licence wording (owner-owned, DRAFT today).** Approve, edit or
   replace P1-P3 in section 2.2, including the "10 ล้านดอลลาร์สหรัฐ" threshold
   sentence and the sales contact. Should the licence page link be shown?
2. **Is "รับทราบ" by pressing the button enough**, or do you want a tick box before
   [ยืนยันดาวน์โหลด] becomes active?
3. **Resume:** may a resumed download skip the confirm group, since consent was
   already given for the same files?
4. **Remove:** add a confirmation, and say that live Thai meetings stop working
   until it is downloaded again?
5. **Missing-model prompt (not built):** where should it appear — on the Live setup
   tab before start, as a blocking card at start, or both? May it deep-link to the
   Settings row?
6. **Meet field visibility:** hide it for "ไมค์อย่างเดียว" as today, or show it
   disabled with a line explaining that system audio is needed?
7. **Participant reminder for Meet (owner-owned, spec Q2):** is the existing tick
   box "ฉันจะแจ้งผู้ร่วมประชุมก่อนบันทึกเสียง" enough, or is Meet-specific text wanted?
8. **Channel labels:** keep "Meet (เสียงระบบ)" / "คุณ", and add a one-line caveat that
   these are channels and not people?
9. **Export header (not built):** show the full link, or the meeting code only? The
   spec treats the link as personal data.
10. **Badge:** should the link in the badge be copyable text only (today) or never
    shown in full on screen during screen sharing?

## 8a. Owner chat decision (2026-12-09) — candidate, not a formal approval

Owner wrote "approve all and start imp" in chat. Recorded as a `candidate`
decision covering this document's wireframes and the DRAFT wording. Implemented
in the model card from section 7: G1 (loading line), G2 (bytes and file count),
G4 (remove confirmation, with Q4's consequence sentence), G5 (error shown on the
row it belongs to), G6 (licence page shown as text), G7 (hosts and file names).
Not implemented: G3 (partial-download badge, needs a native status field), G8/G9
(Meet field, lives in the Meet PR), G10 (verifying/removing states), the
missing-model prompt, and any tick box (Q2 default: pressing confirm is enough).

## 9. Not read, not verified

- No app run, no screenshot, no test run; every "built" claim is from reading source.
- `LiveWorkspace.tsx` and `LiveMeetingPanel.tsx` were read by grep around the Meet
  link only; `LiveWorkspace.css` and `DiarizationSetupPanel.css` were not read.
- `asr_model_download.rs` outside lines 20-234 and `asr_model_setup.rs` were seen
  through grep lines only; `meet_link.rs` and the export code were not opened.
- Whether "ready" also covers a model bundled with the installer, what Live does
  when a model is missing at start, when the Meet badge state is cleared, and
  whether Review shows Meet labels: not verified.
- Design system: token names and the contrast report were read; `DESIGN_SYSTEM.md`,
  `ACCESSIBILITY_REVIEW.md` and component rules were not.
- The two features live in different worktrees (`wt-dlcode`, `wt-meet`); this
  document does not claim they are merged into one build.

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0 | 2026-12-08 | candidate | First wireframes and wireflows for the model download card and Meet link, from source; unbuilt parts marked. | working-tree | Claude |
