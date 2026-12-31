---
version: "0.1.0"
created_at: "2027-01-01"
last_update: "2027-01-01"
status: "beta"
superseded_by: null
attributes:
  domain: "mobile-companion"
  doc_type: "decision"
  scope: "Direction for the phone companion; authorizes Phase 0 only"
  language: "English"
---

# Decision Record — Mobile companion direction

## Document control

| Field | Value |
|---|---|
| Decision owner | Project owner |
| Status | `approved` for the direction and Phase 0 only |
| Date | 2027-01-01 |
| Related requirements | Roadmap mobile and translation items |
| Related specifications | [Mobile companion design](../specs/2027-01-01-mobile-companion-design.md) |
| Superseded by | none |

## Context

The owner asked for a phone that pairs with FUNG Desktop and acts as its interface, surface and input device: press to talk, see the text appear, have mistakes corrected, translate for a foreign speaker, with processing on the desktop in the room. Two independent designs were merged into the linked specification. The owner was told there were 12 open decisions with recommendations and answered in chat: "ตัดสินใจตามที่แนะนำเลย" (decide as recommended).

## Decision

1. Approve **Phase 0 only** (risk spikes). Review its results before anything further.
2. The server is built into the desktop app (FUNGWIRE). No Docker.
3. Add QR pairing that needs no account, beside the current pairing.
4. First mode is Thai dictation, then Thai↔English; other languages later.
5. A GPU is required for translation in v1 (8 GB recommended).
6. Conversations are not saved by default.
7. No talk while a meeting is being recorded in v1.
8. Phone control of room recording comes later, off by default per phone.
9. The phone does not type into other Windows programs in v1.
10. Commercial packaging is recorded outside this repository.
11. iOS is later.
12. "แบบที่ของ Code ทำ" means Claude Code style dictation (confirmed by accepting that reading). The interaction is copied, not the processing location.

## Alternatives considered

| Option | Benefits | Costs/risks | Reason not selected |
|---|---|---|---|
| Docker server on the desktop | Isolated, portable to a Linux room server | Extra install, licence question, GPU and discovery limits | The listener already exists in the app |
| Web page instead of an app | Nothing to install | No microphone on plain-HTTP LAN pages | Cannot be the input device |
| New native Android app | Best audio control | Repeats protocol, identity and UI | Fallback if the audio spike fails |

## Consequences

### Positive

- One install, and talk and translate work on the LAN without an internet service ("local by default").

### Negative / trade-offs

- Live text for foreign speech needs an NVIDIA GPU.
- Mobile work moves ahead of its place in the roadmap for Phase 0.

### Required follow-up

- Finish Phase 0: repeatable Android build, phone audio path, translation test, network matrix.

## Security, privacy, and AI impact

Audio and text stay between the phone and the desktop by default; no cloud fallback for companion text. The guest is told their speech is processed on the computer in the room. Hardening requirements are in the specification.

## Verification and review

- Evidence: [Phase 0 spike report](../verification/implementation-reports/2027-01-01-mobile-companion-phase0-spikes.md)
- Reviewers: project owner (decisions, by chat)
- Revisit trigger: Phase 0 results

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
|---|---|---|---|---|---|
| 0.1.0 | 2027-01-01 | beta | Initial record of the owner's chat decision. | pending | Claude |
