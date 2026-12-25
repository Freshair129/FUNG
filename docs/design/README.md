---
version: "0.1.0b"
created_at: "2026-10-16,Codex"
last_update: "2026-10-22,Codex"
status: "beta"
superseded_by: null
attributes:
  domain: "design-governance"
  doc_type: "index"
  scope: "Current design ownership and historical references"
---

# FUNG Design Index

This index assigns design ownership. Status and runtime acceptance remain in
[Desktop progress](../Desktop/08-real-progress.md), [Mobile status](../Mobile/IMPLEMENTATION_STATUS.md)
and the linked verification reports.

| Topic | Canonical source | Boundary |
| --- | --- | --- |
| Current Desktop layout, wireframes, navigation and journeys | [Studio flow contract](2026-10-16-desktop-navigation-and-flows.md) | Home/Live/Review/Output/Appearance, bottom dock and overlays |
| Per-screen wireframes and state tables (all systems) | [Desktop surfaces](2026-12-06-wireframes-desktop-surfaces.md), [Settings and MCP](2026-12-06-wireframes-settings-and-mcp.md), [Landing, Web and Mobile](2026-12-06-wireframes-mobile-web-landing.md) | Drawn from source on 2026-12-06; structural only, not acceptance evidence |
| Whole-system wireflows (capture, MCP, pairing, Web, Mobile, recovery) | [Wireflows](2026-12-06-wireflows-all-systems.md) | Complements the Studio flow contract; planned MCP-04 flow is marked not built |
| Shared visual rules and semantic tokens | [Quiet Archive Design System](../FUNG_Design_System_v0.1.0/README.md) | JSON token source and generated CSS stay in their existing package path |
| Desktop glass, motion and fallbacks | [Liquid Glass addendum](../FUNG_Design_System_v0.1.0/LIQUID_GLASS_DESKTOP_ADAPTATION.md) | Material rules; Studio frame section is scoped evidence, not native acceptance |
| Brand asset geometry | [Brand kit](../brand-kit/README.md) | Logo assets/identity; do not duplicate semantic token authority |
| Brand identity: strategy, voice, identity colours and type, claims | [BRAND.md](../../BRAND.md) | Survives a redesign; surface rules live in each DESIGN.md |
| Public landing page visual and copy rules | [Landing DESIGN.md](../../src/landing/DESIGN.md) | Applies BRAND.md to `/`; not the app UI |
| Capture input routing | [Device routing](2026-09-20-live-capture-device-routing.md) | Microphone/system-source selection |
| Meeting workflow MVP amendment and visual references | [MVP design amendment](2026-10-22-desktop-meeting-workflow-mvp.md), [mockup evidence](mockups/2026-10-22-desktop-mvp/README.md) | Live system/app source routing, PCM-derived channel waveforms, horizontal settings tabs; runtime status is recorded separately |
| Output destination | [Recording output](2026-09-20-recording-output-destination.md) | New-file root selection and custody of existing roots |
| Recording review/playback/Q&A scope | [P1-B UX](2026-09-17-callmd-desktop-ui.md) and [contracts](../specs/2026-09-17-callmd-desktop-contracts.md) | Retain feature scope; current shell placement follows Studio flow contract |
| Mobile UX | [Mobile product UX](../Mobile/PRODUCT_UX_SPEC.md) | Product IDs are distinct from component/route IDs |
| Cross-platform interfaces | [Interface inventory](interface-inventory.md) | Surface-to-source mapping and explicit evidence limits |
| Historical Desktop chrome | [September refresh](2026-09-19-liquid-glass-desktop-shell-refresh.md), [P1–P4](../Desktop/wireframes/README.md), [CallMD boards](callmd-desktop/wireframes.svg) | Historical sidebar/HUD/three-board presentation; do not use as current shell |
| Design brief | [Frontend brief](FRONTEND_REDESIGN_BRIEF.md) | Wider requirements; not proof every feature is delivered |

Supersession is per topic. Newer evidence does not automatically override an
older security, data, feature or material contract. Preserve runtime imports from
`docs/FUNG_Design_System_v0.1.0/tokens/` when reorganizing navigation.

## CHANGELOG

| Version | Date | Summary |
| --- | --- | --- |
| 0.1.0b | 2026-10-16 | Added current/legacy design ownership and flow entry points. |
| 0.1.1b | 2026-10-19 | Added interface inventory to the design collection and updated its canonical path. |
| 0.1.2b | 2026-10-22 | Indexed the dated Desktop meeting workflow MVP amendment and retained mockup evidence. |
| 0.1.3b | 2026-12-06 | Indexed the full wireframe set (Desktop, Settings/MCP, Landing/Web/Mobile) and whole-system wireflows. |
