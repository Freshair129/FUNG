---
version: alpha
name: FUNG Landing
# Repository document metadata (docs/CONTRIBUTING.md). `version` above is the
# DESIGN.md format version and is left as the format requires.
created_at: "2026-12-25"
last_update: "2026-12-26"
status: "beta"
superseded_by: null
attributes:
  domain: "web-landing"
  doc_type: "surface-design"
  scope: "Public landing page at / (src/landing)"
  language: "English, with Thai copy verbatim"
description: Visual system for the public landing page where people read what FUNG does, where their data goes, and download the Windows beta.
brand: ../../BRAND.md
colors:
  primary: "#171918"
  primary-hover: "#2C312E"
  secondary: "#6F897E"
  tertiary: "#4A5B8B"
  tertiary-hover: "#3F4E77"
  neutral: "#FAF8F3"
  surface: "#FFFEFA"
  surface-inset: "#F0EDE6"
  on-surface-variant: "#505A54"
  outline: "#D6D9D1"
  outline-strong: "#768177"
  marker: "#9A8260"
  local-container: "#E7EEE8"
  on-local: "#3F6150"
  pending-container: "#F4ECDD"
  on-pending: "#765925"
  inactive-container: "#ECEEE8"
  on-inactive: "#59665F"
typography:
  display:
    fontFamily: IBM Plex Sans Thai
    fontSize: 3rem
    fontWeight: 600
    lineHeight: 1.3
  display-latin:
    fontFamily: Fraunces
    fontSize: 3rem
    fontWeight: 400
    lineHeight: 1.12
    letterSpacing: -0.01em
  headline:
    fontFamily: IBM Plex Sans Thai
    fontSize: 1.75rem
    fontWeight: 600
    lineHeight: 1.4
  title:
    fontFamily: IBM Plex Sans Thai
    fontSize: 1.25rem
    fontWeight: 600
    lineHeight: 1.5
  body-lg:
    fontFamily: IBM Plex Sans Thai
    fontSize: 1.125rem
    fontWeight: 400
    lineHeight: 1.7
  body:
    fontFamily: IBM Plex Sans Thai
    fontSize: 1rem
    fontWeight: 400
    lineHeight: 1.625
  label:
    fontFamily: IBM Plex Sans Thai
    fontSize: 0.875rem
    fontWeight: 500
    lineHeight: 1.45
  meta:
    fontFamily: IBM Plex Mono
    fontSize: 0.8125rem
    fontWeight: 400
    lineHeight: 1.5
  wordmark:
    fontFamily: DM Sans
    fontSize: 0.8125rem
    fontWeight: 600
    lineHeight: 1.2
    letterSpacing: 0.34em
spacing:
  xs: 4px
  sm: 8px
  md: 16px
  lg: 24px
  xl: 48px
  section: 96px
  margin: 24px
  rail: 6rem
  measure: 40rem
rounded:
  control: 8px
  sheet: 12px
  pill: 999px
components:
  button-primary:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.neutral}"
    typography: "{typography.label}"
    rounded: "{rounded.control}"
    height: 48px
    padding: 0 24px
  button-primary-hover:
    backgroundColor: "{colors.primary-hover}"
    textColor: "{colors.neutral}"
  button-secondary:
    backgroundColor: "{colors.neutral}"
    textColor: "{colors.primary}"
    typography: "{typography.label}"
    rounded: "{rounded.control}"
    height: 48px
    padding: 0 24px
  button-secondary-hover:
    backgroundColor: "{colors.surface-inset}"
    textColor: "{colors.primary}"
  control-outline:
    backgroundColor: "{colors.outline-strong}"
    height: 1px
  link-inline:
    backgroundColor: "{colors.neutral}"
    textColor: "{colors.tertiary}"
    typography: "{typography.body}"
  link-inline-hover:
    backgroundColor: "{colors.neutral}"
    textColor: "{colors.tertiary-hover}"
  meta-line:
    backgroundColor: "{colors.neutral}"
    textColor: "{colors.on-surface-variant}"
    typography: "{typography.meta}"
  record-sheet:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.primary}"
    typography: "{typography.body}"
    rounded: "{rounded.sheet}"
    padding: 24px
  record-sheet-caption:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.on-surface-variant}"
    typography: "{typography.meta}"
  limits-list:
    backgroundColor: "{colors.surface-inset}"
    textColor: "{colors.primary}"
    typography: "{typography.body}"
    rounded: "{rounded.sheet}"
    padding: 24px
  checksum-block:
    backgroundColor: "{colors.surface-inset}"
    textColor: "{colors.primary}"
    typography: "{typography.meta}"
    rounded: "{rounded.control}"
    padding: 16px
  status-ready:
    backgroundColor: "{colors.surface-inset}"
    textColor: "{colors.primary}"
    typography: "{typography.label}"
    rounded: "{rounded.pill}"
    padding: 4px 12px
  status-trial:
    backgroundColor: "{colors.pending-container}"
    textColor: "{colors.on-pending}"
    typography: "{typography.label}"
    rounded: "{rounded.pill}"
    padding: 4px 12px
  status-planned:
    backgroundColor: "{colors.inactive-container}"
    textColor: "{colors.on-inactive}"
    typography: "{typography.label}"
    rounded: "{rounded.pill}"
    padding: 4px 12px
  path-local:
    backgroundColor: "{colors.local-container}"
    textColor: "{colors.on-local}"
    typography: "{typography.label}"
    rounded: "{rounded.control}"
    padding: 8px 12px
  path-optional:
    backgroundColor: "{colors.neutral}"
    textColor: "{colors.on-surface-variant}"
    typography: "{typography.label}"
    rounded: "{rounded.control}"
    padding: 8px 12px
  local-lamp:
    backgroundColor: "{colors.secondary}"
    rounded: "{rounded.pill}"
    size: 8px
  time-mark:
    backgroundColor: "{colors.marker}"
    width: 1px
    height: 12px
  section-rule:
    backgroundColor: "{colors.outline}"
    height: 1px
---

# FUNG Landing

## Overview

This design system expresses the [FUNG brand](../../BRAND.md) for the public
landing page: the one page where someone decides whether to install the Windows
beta.

The premise is **the catalogue record for one recording, laid on the archive's
front desk.** The page is not a product tour. It is a record a careful person can
read top to bottom: what this is, when this version was made, where the audio is
kept, what leaves the machine and when, what is ready, what is experimental, and
what was not tested. The download sits at the end of that record, after the
limits, the way a signature sits at the end of a form.

The reader runs local models on their own Windows machine and reads release
notes. They distrust privacy claims from software they cannot inspect, so the
page earns trust with specifics and with layout: metadata set in a monospaced
face, a single diagram of where data goes, a readiness ledger, and a checksum
they can copy. Nothing on the page performs intelligence.

The page is still. The brand's territory is a listening desk where a small sage
lamp is lit while the machine works. A web page is not listening to anything, so
here the lamp appears only as a legend mark inside the data-flow diagram, always
with a text label. No meter moves and no lamp pulses on this surface.

The one object on the desk is the brand's memory ribbon, in the hero and nowhere
else. It is the recording the record is about. Everything below it is text,
one diagram, and real screenshots once an approved one exists.

This file keeps the narrative order the product design system (DS-FUNG-001,
section 15.1) already fixed for the landing page, and narrows the rest. Light
theme only.

## Colors

A porcelain ground, one ink, and three small signals. The values are mirrored
from the brand's approved identity colours. Derived values are taken from the
light theme of `fung.tokens.json` (DS-FUNG-001) unless the table says otherwise.
Role names are assigned here.

| Role | Brand color | Value | Origin |
|---|---|---|---|
| `neutral` | Porcelain (mandatory) | `#FAF8F3` | Mirrored |
| `primary` | Ink (mandatory) | `#171918` | Mirrored |
| `secondary` | Sage (mandatory) | `#6F897E` | Mirrored |
| `tertiary` | Slate (optional) | `#4A5B8B` | Mirrored |
| `marker` | Metal (optional) | `#9A8260` | Mirrored |
| `primary-hover` | none | `#2C312E` | Derived here from Ink |
| `tertiary-hover` | none | `#3F4E77` | Derived, DS `action-primary-hover` |
| `surface` | none | `#FFFEFA` | Derived, DS `bg-surface` |
| `surface-inset` | none | `#F0EDE6` | Derived, DS `bg-inset` |
| `on-surface-variant` | none | `#505A54` | Derived, DS `text-secondary` |
| `outline` | none | `#D6D9D1` | Derived, DS `border-subtle` |
| `outline-strong` | none | `#768177` | Derived, DS `border-strong` |
| `local-container` / `on-local` | none | `#E7EEE8` / `#3F6150` | Derived from Sage, DS `state-local` |
| `pending-container` / `on-pending` | none | `#F4ECDD` / `#765925` | Derived, DS `state-pending` |
| `inactive-container` / `on-inactive` | none | `#ECEEE8` / `#59665F` | Derived, DS `state-inactive` |

- **Neutral, Porcelain (#FAF8F3):** The page ground, edge to edge. No gradient,
  texture or noise is laid over it.
- **Primary, Ink (#171918):** All headlines and body text, the mark, and the
  primary button. Ink is the brand's voice, so the one thing the page asks the
  reader to do is asked in ink.
- **Secondary, Sage (#6F897E):** The local lamp in the diagram legend, the
  wordmark, and the bars of the example waveform. Never body text: at 3.56:1 on
  Porcelain it does not meet AA for reading sizes. Text that means "local" uses
  `on-local` on `local-container`.
- **Tertiary, Slate (#4A5B8B):** Inline links and the focus ring. The brand gives
  Slate the meaning "a thing you can trace back to its source", and on this page
  a link is exactly that: to the data-flow page, the release notes, the checksum.
  Never a button ground and never a filled area.
- **Marker, Metal (#9A8260):** Time-mark ticks only, 1px wide. Never text.
- **Surface (#FFFEFA) and Surface inset (#F0EDE6):** The two tonal steps that
  separate a sheet or an inset block from the ground.
- **Pending and Inactive pairs:** Readiness labels for "ทดลอง" and "กำลังทำ".
- **Outline (#D6D9D1):** Section rules and sheet edges. Decorative; it is not
  relied on to make a control perceivable. **Outline strong (#768177)** edges the
  secondary button, where a 3:1 boundary is needed.

Clay `#B0553F` is not used. This page has no destructive action and no recording
state.

Measured contrast for every text pair declared in the component tokens is listed
at the end of the Components section.

## Typography

IBM Plex Sans Thai carries everything a person reads. IBM Plex Mono carries what
the system knows: version, date, file size, checksum, time marks. DM Sans sets
the wordmark and Latin product names inside Thai text.

- **Display:** The page headline, once. Thai, weight 600, line height 1.3 so
  stacked vowels and tone marks do not collide. At widths under 640px it steps
  down to 2.125rem.
- **Display Latin:** Fraunces, for a headline that is entirely Latin. The page
  has one: "Local by default. Connected by choice." Never applied to Thai, and
  never mixed with Thai in one line.
- **Headline:** One per section.
- **Title:** Entry titles inside a section, and the diagram's node names.
- **Body lg:** The lede under the headline.
- **Body:** All running text, at 1rem and 1.625. Nothing a reader needs is set
  smaller than this.
- **Label:** Buttons, readiness labels, diagram path labels.
- **Meta:** IBM Plex Mono with tabular figures. The release line, section time
  marks, captions that state when a screenshot was taken, and the checksum.
- **Wordmark:** DM Sans, tracked 0.34em, Latin only.

Thai text takes no letter spacing, positive or negative, at any size. Weights are
400, 500 and 600; no light weight is used.

Fonts are bundled with the site, not loaded from a remote host. The live page
currently bundles IBM Plex Sans Thai and DM Sans only. Fraunces and IBM Plex Mono
are approved in the brand file with licensing not yet verified; until each is
verified and bundled, Display Latin falls back to DM Sans and Meta to
`ui-monospace, monospace`.

## Layout

A record, read downward. Content sits in a column of 40rem, with a 6rem rail to
its left that carries the section's time mark in Meta, in the place a catalogue
card carries its reference number. Maximum page width is 72rem. Where a section
has a sheet (a screenshot, the diagram, the ledger), it may extend to the right
of the column up to the page width; the text column never widens.

Under 768px the rail folds above the section headline and page margins are 24px.
Sheets (the diagram, the ledger) run the full page width inside the margins.

Sections are separated by 96px and a section rule, in this fixed order:

1. **Hero.** Release line in Meta, the tagline as Display, a lede that contains
   the words "ตามค่าเริ่มต้น" and an inline link to the data-flow page, then two
   buttons. The primary button scrolls to the Download section; it does not start
   a download. The memory ribbon is a band under the text, as wide as the
   viewport up to the picture's own width (1672px). From 1024px up the band is
   pulled up by a quarter of its height, so the lower part of the text sits on
   the picture's empty ground and never on the ribbon itself. Under 1024px the
   band starts below the buttons and nothing overlaps it. (The first draft set
   this break at 768px; at that width the text column reaches the ribbon's
   upper right loop.)
2. **How it works.** The sequence from audio to checked work, with one real
   screenshot in a record sheet. Until a screenshot of the published build has
   been captured and approved, the example waveform stands in its place,
   captioned as a drawing.
3. **Where your data goes.** Display Latin headline and the data-flow diagram.
4. **Readiness and download.** The readiness ledger, then the limits list, then
   the download button and checksum, in that reading order.
5. **Closing.** One line and a link to the release notes.
6. **Footer.**

The header is 64px and not sticky: mark and wordmark on the left, three anchor
links, one secondary button on the right.

Scrolling is ordinary document scrolling. No pinned scenes, no scroll-driven
progress, and no content that waits for an animation before it can be read or
clicked.

## Elevation & Depth

Flat. Depth comes from two tonal steps (Surface above Neutral, Surface inset
below it) and from a 1px Outline. Nothing floats over anything else.

There is no drop shadow, no blur, no glass layer, no overlapping card, and no
element positioned over a screenshot or over the ribbon. The hero text sits on
the empty ground of the ribbon image, which is the one sanctioned overlap. If something needs to feel more important, it
moves earlier in the record or gets more space.

## Shapes

Three radii, following the product design system: 8px for controls, 12px for
sheets and inset blocks, and a pill for readiness labels only. Buttons are 8px,
not pills, so they read as keys on an instrument and stay distinct from labels.

Images are never cropped to a circle or an organic shape. Screenshots keep their
own window corners inside a 12px sheet.

## Components

- **Button primary:** Primary ground, Neutral text, Label type, 8px corners, 48px
  tall. Hover changes the ground to Primary hover over 120ms. It does not lift,
  scale or gain a shadow.
- **Button secondary:** Neutral ground, Primary text, a 1px Outline strong edge.
  Hover changes the ground to Surface inset.
- **Link inline:** Tertiary text, underlined at all times. Hover darkens it to
  Tertiary hover. An external link says where it goes in its text.
- **Focus:** A 2px Tertiary ring at 3px offset on every interactive element,
  visible on keyboard focus and never removed.
- **Meta line:** Meta type in On surface variant. Used for the release line
  ("FUNG v… · Windows x64 · public beta"), section time marks and file facts.
- **Record sheet:** Surface ground, 12px corners, 1px Outline edge, 24px padding.
  Holds one screenshot, the diagram, or the ledger. Its caption is Meta in On
  surface variant and states what is shown and when it was captured.
- **Readiness ledger:** A table inside a record sheet: feature, readiness label,
  one sentence. The three labels are the brand's only readiness vocabulary, and
  each pairs its colour with a shape so it survives without colour:
  `● พร้อมใช้` (status-ready), `◐ ทดลอง` (status-trial), `○ กำลังทำ`
  (status-planned). Under 640px each row stacks as feature and label, then the
  note, so that no limitation sits off screen.
- **Data-flow diagram:** The page's only illustration. One node for "เครื่องของคุณ"
  and one for each outside service. A path that stays on the machine is a solid
  line with a path-local label and the local lamp. A path that leaves is a dashed
  Outline strong line with a path-optional label that names the switch which
  turns it on. Every path has a text label; no path is explained by colour or
  line style alone.
- **Local lamp:** An 8px Secondary dot. Appears only in the diagram legend and on
  path-local labels, always beside the words it stands for. Static.
- **Limits list:** Surface inset ground, 12px corners, Body type. The five facts
  the brand requires before any invitation to download: unsigned installer,
  Windows x64 only, model download required, summary needs Ollama, beta. It is
  placed directly above the download button, and the two are never separated by
  another component.
- **Checksum block:** Surface inset ground, Meta type. It holds the command
  that computes the installer's SHA-256 and sits beside a link to the release
  notes that publish the value. The hash itself is not printed on the page: the
  download link always resolves to the latest release, and the site is deployed
  by hand, so a printed hash would be wrong between a release and the next
  deploy.
- **Memory ribbon:** The brand artwork, used once, in the hero. Shown as made:
  no filter, tint, opacity change, mask or crop into a shape. Its ground must
  meet Neutral with no visible seam, so the asset is exported with a ground of
  `#FAF8F3` or with transparency; a seam is never hidden with a gradient fade.
  Static: it does not move with scroll or pointer. Decorative, so it has empty
  alternative text and is hidden from assistive technology. No chip, card,
  caption, time code or transcript line is laid on it, because that would
  present artwork as the product. The source PNG is about 1.6 MB and its ground
  measures about `#F8F5EE`, so the page serves a derivative of it: see
  "Ribbon derivative" below.
- **Example waveform:** Secondary bars on Neutral with Marker time-mark ticks
  below. A drawing of a finished recording, captioned as an example. Static.
- **Section rule:** 1px Outline, full page width.
- **Logo:** The mark at 28px in Primary with the wordmark beside it in Secondary,
  clear space of a quarter of the mark's width. The mark is never boxed, tinted
  outside these two colours, or given an effect. The wordmark is a logotype, not
  reading text.

Measured contrast (WCAG 2.x relative luminance) for the declared text pairs:

| Component | Text on ground | Ratio |
|---|---|---|
| button-primary | `#FAF8F3` on `#171918` | 16.65 |
| button-primary-hover | `#FAF8F3` on `#2C312E` | 12.48 |
| button-secondary, body text | `#171918` on `#FAF8F3` | 16.65 |
| button-secondary-hover, limits-list, checksum-block, status-ready | `#171918` on `#F0EDE6` | 15.11 |
| record-sheet | `#171918` on `#FFFEFA` | 17.51 |
| link-inline | `#4A5B8B` on `#FAF8F3` | 6.26 |
| link-inline-hover | `#3F4E77` on `#FAF8F3` | 7.71 |
| meta-line, path-optional | `#505A54` on `#FAF8F3` | 6.75 |
| record-sheet-caption | `#505A54` on `#FFFEFA` | 7.10 |
| status-trial | `#765925` on `#F4ECDD` | 5.55 |
| status-planned | `#59665F` on `#ECEEE8` | 5.15 |
| path-local | `#3F6150` on `#E7EEE8` | 5.86 |

Non-text: Outline strong on Neutral is 3.82 (secondary button edge), Secondary on
Neutral is 3.56 (lamp, waveform bars), Marker on Neutral is 3.45 (time marks).
Outline on Neutral is 1.35 and is decorative only.

These are calculated ratios for declared pairs. They are not a test of the
rendered page, of focus visibility, or of keyboard operation.

### Ribbon derivative

`assets/porcelain-memory-ribbon.webp` is what the page serves. It is made from
`assets/porcelain-memory-ribbon.png`, which stays as the source: each channel is
scaled so the empty ground reads `#FAF8F3` (gain about R 1.008, G 1.012,
B 1.021), then saved as lossy WebP at quality 88, 1672 by 941, about 74 KB. The
ribbon itself brightens by the same one to two percent. This is a white-point
match so the picture meets the page, not a colour treatment. Regenerate it from
the source PNG if the page ground changes.

## Do's and Don'ts

- **Do** put the limits list before the download button in reading order, on
  every breakpoint.
- **Do** keep "ตามค่าเริ่มต้น" and the data-flow link in the same block as the
  tagline.
- **Do** set every machine fact in Meta: version, date, size, checksum, time.
- **Do** caption every screenshot with what it shows and when it was captured,
  and show it unedited.
- **Do** give every readiness label and every diagram path a text label and a
  shape as well as a colour.
- **Do** keep the text column at 40rem.
- **Do** use the memory ribbon once, in the hero, exactly as made.
- **Don't** animate a level meter, a recording timer or a lit lamp. Nothing is
  being recorded on this page.
- **Don't** float cards, chips or metrics over the hero, the ribbon or a
  screenshot.
- **Don't** use a gradient, glow, blur, glass surface, noise texture or drop
  shadow.
- **Don't** fill a section or a button with Tertiary. It is for links and focus.
- **Don't** set text in Secondary or Marker.
- **Don't** apply letter spacing to Thai, including negative tracking on large
  headlines, and do not set Thai in Fraunces.
- **Don't** pin a section, hijack scrolling, or delay text behind an animation.
- **Don't** use stock photographs, people in meetings, robots, mascots, or any
  decorative render other than the memory ribbon.
- **Don't** show a feature in the ledger as `● พร้อมใช้` unless the brand file
  lists its claim as approved.
- **Don't** load fonts, scripts or images from a third-party host.
