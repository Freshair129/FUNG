---
name: "FUNG"
tagline: "ประชุมจบ งานเดินต่อ เสียงไม่ออกจากเครื่อง"
specVersion: "0.3.0"
version: 2
language: en
type: master
# Repository document metadata (docs/CONTRIBUTING.md). `version` above is the
# brand file's own revision number and serves as the document version.
created_at: "2026-12-25"
last_update: "2026-12-26"
status: "beta"
superseded_by: null
attributes:
  domain: "brand"
  doc_type: "brand-identity"
  scope: "FUNG identity: strategy, voice, visual primitives, claims"
  language: "English, with Thai copy verbatim"
---

# FUNG

Written 2026-12-25 from existing project sources: `PRODUCT.md` (0.2.0b),
`docs/brand-kit/`, `docs/FUNG_Design_System_v0.1.0/` (DS-FUNG-001, beta), the
release notes for v0.1.2 to v0.1.5, and the marketing plan v0.3 (kept in the
owner's marketing workspace, outside this repository).

This file is written in English for agents. **Public copy is written in Thai**
(see Voice > Tonal Rules). Thai lines below are given verbatim and must not be
translated back from the English gloss.

The owner confirmed this file on 2026-12-25, including the references, slogans,
phrases, colour status labels and visual territory that an agent had proposed.
That confirmation covers identity only. It does not approve the draft candidates
under Governance > Claims, which still need checking on the published installer.

Version 2 (2026-12-25): the owner decided to keep the porcelain memory ribbon as
brand artwork. See Visual > Photography & Illustration. Version 1 allowed
diagrams only and left the ribbon out.

## Strategy

### Overview

FUNG (ฟัง, Thai for "listen") is a local-first meeting agent for people who meet
in Thai. It records, transcribes and summarizes on the user's own Windows
computer, with a summary model the user chooses and runs themselves.

The name is the product: FUNG is the romanization of ฟัง. No longer origin story
is recorded in the project sources, so none is told.

What it really does is keep a conversation usable after it has ended, without
the conversation having to pass through someone else's servers first. The
recording, the transcript, the summary and the follow-up tasks stay on one
machine, and each can be traced back to the audio it came from.

The structural problem is not note-taking. It is that getting a usable record of
a Thai meeting has meant handing the audio to a cloud service, and that the
output of such services is hard to check against what was actually said.

Before: a meeting ends, the audio is on a vendor's cloud or nowhere, and the
follow-up depends on someone's memory. After: the meeting ends, the record is on
the user's machine, and the work continues from evidence they can replay.

Long-term ambition: an assistant that works alongside the meeting itself
(ฟัง → เข้าใจ → ค้นข้อมูล → ลงมือทำ), using only the knowledge and tools the
user has granted. This is the product direction confirmed on 2026-10-25. It is
an ambition, not a present capability; see Governance > Claims.

### Audience

Primary audience: Thai speakers who already run local AI on their own Windows
machine (Ollama or similar, a 4 to 8 GB GPU) and who have meetings, client
calls, classes or interviews in Thai worth keeping. They install tools
themselves, read release notes, and know what a SHA-256 is.

They already believe local models are good enough for real work and that their
data should stay on hardware they control. They are skeptical of closed-source
software that claims privacy, of "AI" branding without a named model, of
accuracy claims without numbers, and of anything that hides its limits.

Secondary audiences:
- Researchers, graduate students and journalists who transcribe interviews with
  sensitive sources. Same privacy motive, far less tolerance for setup.
- Small accounting, legal and consulting offices with confidential client
  meetings. Privacy is the buying reason; they expect a signed installer and
  someone to call.

Not for: teams that want a bot to join every call and push notes into a CRM,
anyone who needs it working in two minutes with no setup, and anyone looking for
covert in-meeting answers.

### Positioning

Category: a local-first meeting agent for Thai-language meetings.

Not a cloud notetaker. Not a meeting bot. Not a transcription API. Not a
recording gadget. Not a covert answer engine. Not open source.

The market has layers: summaries built into a meeting platform and its cloud,
cloud notetakers that send a bot, hardware recorders, and local-first tools.
FUNG sits in the local-first layer and is built around Thai.

Structural differentials:
- Local by default: recording, transcription and summary run on the user's
  machine; cloud paths are off until the user turns them on with their own key
- Thai first: live Thai transcription uses a Thai-specific model that runs on CPU
- The user brings the summary model; FUNG ships none and charges for none
- No bot joins the meeting; FUNG listens from the user's own computer
- Limits are published with every release, including what was not tested

Territory: listening that stays with the listener. FUNG owns the idea that a
meeting record should be made where the meeting was heard.

### Personality

Archetype: The Archivist / The Quiet Instrument.

Attributes: Calm, Precision, Privacy, Honesty, Tactility, Restraint.

What it IS: Calm. Precise. Tactile. Private. Plain-spoken about its limits.

What it is NOT: Not theatrical. Not coercive. Not more certain than its
evidence. Not hype-driven. Not a surveillance tool.

### References & Anti-References

#### References

- **A professional field recorder:** Borrow the always-visible
  record state and level meter, and the sense of a single-purpose instrument
  that will not lose the take. Do not borrow the dense control chrome or the
  assumption that the operator is an audio engineer.
- **A private archive's catalogue:** Borrow provenance as a habit:
  every item dated, sourced and findable. Do not borrow dust, nostalgia or
  institutional gravity.
- **A well-kept changelog:** Borrow the discipline of stating what
  changed, what is still broken and what was not tested. Do not borrow developer
  jargon in copy meant for non-developers.
- **Call.md**: Borrow only its task order (prepare, live proof, transcript,
  intelligence, export). Do not borrow its logo, copy, screenshots, visual
  identity or interaction model. (Recorded in `DESIGN.md` and `PRODUCT.md`.)

#### Anti-References

- **Generic AI SaaS:** Reject purple gradients, neon accents, floating metric
  cards, and headlines about intelligence or transformation.
- **Covert answer tools (Cluely and similar):** Reject anything hidden from the
  other people in the conversation. FUNG is disclosed, asks before acting, and
  shows where an answer came from.
- **Cloud notetaker marketing:** Reject accuracy percentages without a source,
  "secure" as a bare adjective, and time-saved claims.

### Promise

Core promise (the first line is the approved brand promise in DS-FUNG-001):
- Local by default. Connected by choice.
- You choose the model.
- If FUNG is not sure, it says so.
- What is not ready is labelled as not ready.

Base message: FUNG listens to your Thai meetings on your own machine and turns
them into work you can check, and nothing leaves that machine unless you decide
it should.

Synthesizing phrase: ฟังให้ครบ เก็บไว้กับคุณ. (Listen to all of it. Keep it with
you.)

### Guardrails

Tone summary: Calm, precise, private, honest, unhurried.

What the brand cannot be:
- A hype AI brand
- A surveillance or covert-recording brand
- A brand that presents inference, speaker identity or coaching as verified fact
- A brand that claims compliance, certification or accuracy it cannot evidence
- A brand that makes privacy a paid feature
- An "open source" brand (the owner decided on 2026-12-18 not to open the source)

Litmus test: If it sounds more certain than the evidence, or hides a limit the
user would want to know before installing, it is wrong.

## Voice

### Identity

We are FUNG. We listen to your meetings on your computer, in Thai, and we keep
what we hear there. We are not in the room as a bot and we are not a service you
upload to.

We do not ship a summary model. You already have one, or you can pick one, and
it runs on your hardware. We think that is how it should be: your model, your
machine, your meeting.

We are a beta, and we say so. Each release lists what is still broken and what
we did not test. If something has not passed acceptance, we call it experimental
or we do not talk about it.

Essence: We listen where you are, and we tell you exactly what we heard and how
sure we are.

### Tagline & Slogans

Primary: **"ประชุมจบ งานเดินต่อ เสียงไม่ออกจากเครื่อง"** (owner decision,
2026-12-17). Wherever it appears, the words "ตามค่าเริ่มต้น" and a link to the
data-flow page must be on the same surface. It must not appear beside any wording
that implies the app never uses the internet.

Alternatives:
- "ฟังให้ครบ เก็บไว้กับคุณ"
- "Local by default. Connected by choice." (English-language contexts)
- "FUNG ในสิ่งที่เค้าไม่ได้พูด แล้วเราจะได้ยินสิ่งที่เค้าต้องการ" is a campaign
  line only (owner decision, 2026-12-17). It is never the primary tagline,
  because it can be read as mind-reading.

Slogans by context:
- Website hero: "ประชุมจบ งานเดินต่อ เสียงไม่ออกจากเครื่อง"
- Local-AI communities: "โมเดลของคุณ เครื่องของคุณ ประชุมของคุณ"
- Data-flow page: "อยู่บนเครื่องตามค่าเริ่มต้น ออกเมื่อคุณเปิดเอง"
- Release notes: "อะไรยังไม่ได้ทดสอบ เราเขียนไว้ตรงนี้"
- Empty state: "ยังไม่มีการบันทึก เริ่มฟังได้เมื่อคุณพร้อม"

### Message Pillars

**อยู่กับคุณ (It stays with you)**
- ตามค่าเริ่มต้น เสียงและบันทึกอยู่บนเครื่องของคุณ
- คลาวด์เป็นตัวเลือกที่คุณเปิดเอง ด้วยคีย์ของคุณเอง

**ภาษาไทยมาก่อน (Thai first)**
- ถอดเสียงสดภาษาไทยด้วยโมเดลที่ทำเพื่อภาษาไทย รันบน CPU
- ชื่อและข้อความต้องอ่านได้ทั้งไทยและอังกฤษ

**คุณเป็นคนเลือก (You choose)**
- เลือกโมเดลสรุปเอง ใช้การ์ดจอที่คุณมีอยู่
- เลือกเองว่าอะไรจะออกจากเครื่อง

**บอกตรง ๆ (Plainly stated)**
- ทุกรุ่นมีรายการสิ่งที่ยังไม่ได้แก้และยังไม่ได้ทดสอบ
- ฟีเจอร์ที่ยังไม่ผ่านการตรวจรับ ติดป้ายว่า "ทดลอง"

**ตรวจสอบได้ (Checkable)**
- Direction pillar. Summaries and tasks trace back to the source audio.
- Not for public copy until confirmed on the published installer; see
  Governance > Claims.

### Phrases

- "FUNG อ่านว่า ฟัง"
- "ฟังให้ครบ เก็บไว้กับคุณ"
- "ฟังบนเครื่องคุณ ไม่ใช่บนคลาวด์ของใคร"
- "โมเดลของคุณ เครื่องของคุณ ประชุมของคุณ"
- "ถ้าไม่แน่ใจ FUNG จะบอกว่าไม่แน่ใจ"
- "ไม่มีบอตเข้าห้อง มีแค่เครื่องของคุณที่ฟังอยู่"
- "Local by default. Connected by choice."

### Vocabulary

| Concept | We call it | Not |
|---|---|---|
| The product | FUNG (ฟัง) on first mention, then FUNG | Fung, fung, ฟัง AI |
| Speech to text | ถอดเสียง | แปลงเสียงด้วย AI อัจฉริยะ |
| The summary model the user supplies | โมเดลของคุณเอง (BYOM in technical communities) | AI ของเรา, โมเดลของ FUNG |
| Data leaving the computer | ออกจากเครื่อง | ซิงก์, อัปโหลดอัตโนมัติ |
| An agent that joins a call | บอต, and only to say FUNG has none | ผู้ช่วยเข้าห้อง |
| Feature readiness | พร้อมใช้ / ทดลอง / กำลังทำ | เร็ว ๆ นี้, เบต้าฟีเจอร์ |

### Tonal Rules

- Write public copy in Thai. Use English only for product names, model names and
  technical terms the audience already uses in English.
- Formal Thai with a conversational edge. Short sentences.
- Name the mechanism, not the benefit: "ถอดเสียงบนเครื่องด้วย OpenThai Edge"
  over "ถอดเสียงอัจฉริยะ".
- Every privacy statement carries "ตามค่าเริ่มต้น" and says what the exception is.
- State a limit before someone asks. Every invitation to download lists: unsigned
  installer, Windows x64 only, model download required, summary needs Ollama,
  beta.
- Numbers only when measured and cleared for publication. No accuracy figures.
- Never present inference, speaker identity or a suggestion as fact.
- No superlatives. No exclamation marks.
- Use "เรา" for FUNG and "คุณ" for the reader. Never "ผู้ใช้งาน" in copy
  addressed to them.
- When comparing with another tool, say who that tool suits better.
- Never advise on the law. Recording consent is the user's responsibility, and
  the copy says so.

Identity boundaries:
- We are not a cloud service.
- We are not a meeting bot.
- We are not a compliance product.
- We are not open source.
- We are not a tool for recording people without their knowledge.

| We Say | We Never Say |
|---|---|
| "ตามค่าเริ่มต้น เสียงไม่ออกจากเครื่อง" | "ออฟไลน์ 100%", "ไม่มีการเชื่อมต่ออินเทอร์เน็ตเลย" |
| "เรายังไม่เผยแพร่ตัวเลขความแม่นยำ ลองกับเสียงของคุณเองได้ฟรี" | "แม่นยำที่สุด", "แม่นกว่าเจ้าอื่น" |
| "การขอความยินยอมอัดเสียงเป็นหน้าที่ของคุณ" | "ถูกต้องตาม PDPA" |
| "สรุปด้วยโมเดลของคุณเอง" | "AI อัจฉริยะที่เข้าใจทุกการประชุม" |
| "ส่วนทดลอง ยังไม่ผ่านการตรวจรับ" | "พร้อมใช้งาน" for anything unaccepted |
| "ตัวติดตั้งยังไม่มีลายเซ็นโค้ด ตรวจ SHA-256 ก่อนติดตั้ง" | "ปลอดภัย 100%" |
| "FUNG ไม่ใช่โอเพนซอร์ส" | "โอเพนซอร์ส", "โค้ดเปิด" |

## Visual

### Logo & Marks

Primary mark: the FUNG mark (`fung-mark.svg`). It has no background of its own
and takes the colour of the text around it. Variant: the app icon
(`fung-app-icon.svg`), the one use that places the mark on a tile.

Clear space: at least a quarter of the mark's width on every side.

Minimum size: 24 px in an interface, 16 px as a favicon.

Never: stretch it, box it outside the app icon, recolour it outside the approved
colours, or add effects.

Source files: `docs/brand-kit/logo/`. `Quiet Archive.png` there is the original
concept sheet and is reference only.

### Core Colors

Values are the `brand` group of `fung.tokens.json` (DS-FUNG-001, beta). The
meanings follow the colour names used in the 2026-08 design proposal.

- **Porcelain** `#FAF8F3` (mandatory). The ground. A quiet, warm white that
  reads as a working surface rather than a screen.
- **Ink** `#171918` (mandatory). The voice. Never pure black.
- **Sage** `#6F897E` (mandatory). Local. The colour of something happening on
  this machine and staying here.
- **Slate** `#4A5B8B` (optional). Evidence. The colour of a thing you can trace
  back to its source.
- **Metal** `#9A8260` (optional). Provenance and durability, in small amounts.

Avoid: purple gradients, neon accents of any hue, and large fields of dark blue
or slate.

The token file also defines Clay `#B0553F`. It signals a state, not identity, so
its use is left to each `DESIGN.md`.

### Typefaces

- **IBM Plex Sans Thai**, the brand voice for Thai and for interface text.
  Fallback: `"DM Sans", system-ui, sans-serif`.
  Licensing: SIL Open Font License 1.1. Verified against the licence file shipped
  with the font package (2026-12-25); the app bundles it as
  `@fontsource/ibm-plex-sans-thai`.
- **DM Sans**, the Latin companion. Fallback:
  `"IBM Plex Sans Thai", system-ui, sans-serif`.
  Licensing: SIL Open Font License 1.1. Verified the same way.
- **Fraunces**, display. Fallback: `"IBM Plex Sans Thai", serif`.
  Licensing: not verified in this pass.
- **IBM Plex Mono**, for things the system knows: timestamps, versions, hashes.
  Fallback: `ui-monospace, monospace`.
  Licensing: not verified in this pass.

### Photography & Illustration

Mood: quiet, exact, unpeopled, real.

Subjects: the real application on a real screen, unedited; waveforms; time
marks; a desk with the work on it and the person absent.

Avoid: stock photographs of people in meetings, robots, glowing brains, any
mascot, and any screenshot retouched to look better than the product.

Illustration: diagrams only, and only to explain where data goes. The memory
ribbon below is the single exception.

Brand artwork: **the porcelain memory ribbon** (owner decision, 2026-12-25). A
strip of porcelain-white textured material that curls across an empty ground,
pinned along its edges with small brass marks. It stands for one recording as a
physical object: the strip is the audio, the brass pins are its time marks. It
is the only piece of brand artwork. The landing design in DS-FUNG-001 (section
15.1) and the 2026-12-17 marketing plan already treated it as such.

- It is artwork, never evidence. It does not stand in for a screenshot, and
  nothing placed on or beside it may suggest it shows the product working.
- One ribbon. No second render, no variant in another colour, and no other
  decorative three-dimensional object.
- It is shown as made: not recoloured, filtered, or given a glow.
- Source file: `src/landing/assets/porcelain-memory-ribbon.png`. How the image
  was made and who holds rights to it are not recorded in the project sources.
  Not verified.

### Art Direction

Design keywords: Quiet Archive. Porcelain ground. One ink. Waveform and time
mark. One memory ribbon. Visible state. No glow. No other ornament.

Direction statement: The identity should communicate an instrument that is
listening and a record that is being kept, not an assistant performing
intelligence. Calm comes from telling the truth about state.

Visual territory: **the listening desk of a private sound archive.** A pale
porcelain work surface under even light. One recording in front of you, with its
waveform and its time marks, and a card that says when it was made and where it
came from. A single small sage lamp that is lit while the machine is working
here and nowhere else. Nothing glows, nothing floats, and nothing is on the desk
that is not part of the work.

This territory is brand-wide. Each surface narrows it into its own premise.

## Governance

### Naming

- The name is FUNG, in capitals. Write "FUNG (ฟัง)" on first mention in any
  public piece.
- Names must stay readable in both Thai and English.
- Releases are named by version and stage: "FUNG v0.1.5, Windows x64 public beta".
- Feature readiness uses three labels only: พร้อมใช้, ทดลอง, กำลังทำ.

No naming pattern for features has been established. None is invented here.

### Claims

Approved (owner decision or cited evidence):
- "ตามค่าเริ่มต้น เสียงไม่ออกจากเครื่อง", always with "ตามค่าเริ่มต้น" and a link
  to the data-flow page. Evidence: owner decision 2026-12-17; code check
  2026-12-20 (note `prelaunch/README.md` in the owner's marketing workspace,
  outside this repository). Not yet backed by a packet capture on the
  published installer.
- "ติดตั้งบน Windows x64 อัดเสียงจากไมโครโฟน และเห็นข้อความถอดสดภาษาไทย".
  Evidence: `docs/releases/v0.1.2.md`, verification table (owner-reported).
- "ถอดเสียงภาษาไทยด้วย OpenThai Edge ซึ่งรันบน CPU". Evidence:
  `docs/releases/v0.1.2.md`.
- "คลาวด์ปิดอยู่ตามค่าเริ่มต้น และต้องใช้คีย์ของคุณเอง". Evidence: code check
  2026-12-20 (`policy.rs`, `TierPolicy::default`).
- "ตรวจ SHA-256 ของตัวติดตั้งได้จากบันทึกรุ่น". Evidence: `docs/releases/`.
- "ไม่มีบอตเข้าห้องประชุม". Evidence: `AGENTS.md` feature map (capture is the
  local microphone and system audio) and the draft `prelaunch/data-flow-page.md`
  in the owner's marketing workspace, outside this repository (Zoom
  import downloads files from the user's account). Read from code and documents;
  no separate acceptance test.

Draft candidates, not approved. Each needs the owner to confirm it on the
published installer first:
- Works with any meeting app (through system-audio capture).
- Every summary item links back to its source audio.
- Usable without an account.
- Export to SRT, VTT, TXT, JSON, CSV and Minute of Note.

Requires owner review before use: any comparison that names a competitor, any
price, any statement about paid plans, and any statement about the law.

Prohibited:
- "ออฟไลน์ 100%" or any claim that the app never uses the internet.
- "ถูกต้องตาม PDPA" or any compliance or certification claim.
- "แม่นยำ", any accuracy comparison, and any Thai ASR test figure (owner
  decision 2026-12-18).
- "โอเพนซอร์ส".
- Promotion of per-app audio capture (acceptance E5 not passed), speaker
  separation or voice identity (the add-on pins libraries with published
  advisories), the in-meeting assistant, MCP tools, or the mobile app.

An agent may draft a candidate claim. It stays a draft until the owner approves
it and evidence is attached.

### Accessibility Commitments

Target, as stated in `PRODUCT.md`: WCAG 2.2 AA contrast and keyboard-operable
desktop workflows.

Beyond the target:
- Recording, local, inferred and error states are never shown by colour alone;
  each has a text label or a shape.
- Every audio-only signal has a visible equivalent.
- Non-essential motion is off when the system asks for reduced motion.
- Thai text keeps a readable line height and no added letter spacing.

This is the commitment, not a certification. The design system's contrast report
covers declared solid-colour pairs only. Keyboard operation, focus visibility and
conformance as a whole are checked separately, by testing and by people, and
that work is not recorded as done.
