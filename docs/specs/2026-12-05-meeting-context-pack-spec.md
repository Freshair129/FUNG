---
version: "0.1.0b"
created_at: "2026-12-05T00:00:00+07:00,Claude,base-df003ac"
last_update: "2026-12-05T00:00:00+07:00,Claude"
status: "candidate"
superseded_by: null
attributes:
  domain: "meeting-agent-context"
  doc_type: "feature-spec"
  scope: "Per-project glossary and meeting context attached to small local-model prompts"
  language: "English"
---

# FUNG — Meeting Context Pack Specification

## 1. Product contract

FUNG ships no language model. The operator runs a small local model (loopback Ollama). Small models fail on names, product terms and mis-transcribed words, but do well when told what to choose between. The **context pack** is a small, operator-curated, budgeted set of facts (project, meeting, attendees, glossary, prior-meeting items) attached to each local copilot question so the model resolves terms instead of guessing.

Example: ASR hears "ผมอยากได้อีโต้มาใช้". The project is motorcycle sales and its confirmed glossary maps the misheard form "อีโต้" to "ฟีโน่". The draft shows the original text, the interpretation, and an uncertainty label if "อีโต้" is also a real word.

Status: **target specification, draft, not reviewed or approved.** Nothing here is implemented. All evidence below marked VERIFIED was read in the repository at `df003ac` plus branch `docs/meeting-agent-local-copilot-spec`; no test, build or model was run.

Parents: [Meeting Agent spec §16](2026-09-21-meeting-agent-participation-spec.md), [Domain map](../architecture/MEETING_INTELLIGENCE_DOMAINS.md), [Knowledge evidence](2026-09-21-meeting-knowledge-evidence-spec.md), [Transcript pipeline adaptation §7](2026-09-21-fung-meeting-transcript-pipeline-adaptation.md).

## 2. Decisions and boundary

- Phase 1 injects context **only at question/answer time**. It does not change ASR decoding.
- Context is reference for interpreting terms. It is never a citable source: an answer still needs evidence references (MA-L05).
- Raw transcript text is never rewritten. Interpretations are stored and shown beside the original.
- Retrieval stays lexical in phase 1. The glossary expands the query. Vector retrieval through GenesisBlockDB is a later, separately gated phase (§10).
- No new egress, no cloud model, no BYOM. Loopback only.
- Non-goals: shipping a model, automatic transcript rewrite, auto-accepted terms, ASR biasing (phase 2), mobile surfaces, speaker identification dependency.

## 3. Verified starting point

| Area | Finding (VERIFIED unless noted) |
| --- | --- |
| Model call | `src-tauri/src/meeting_agent_model.rs`: loopback-only Ollama `/api/chat`, `format:"json"`, input cap `12_000` bytes, at most 8 evidence items, 4,000 answer characters; system prompt already treats evidence as untrusted. Missing provider returns `MEETING_AGENT_MODEL_NOT_CONFIGURED`. |
| Ask call site | `lib.rs` near the agent ask path runs `search_selected_meeting_knowledge`, then `generate` (injection point). |
| Policy | `meeting_agent.rs`: rate limits, 4,000-character input cap, `LocalDraftContent::{Grounded, NeedClarification}`, draft hashes. |
| Knowledge | `meeting_knowledge.rs`: collections with `project_id`, chunking about 3,000 characters, sealed payloads, lexical `search_selected_knowledge` with ACL/version filtering before decryption, at most 8 results with exact citations. |
| Existing homes | `summaries` (prior meeting), `recording_participants` roster, `meeting_session_contexts` (selected collections, temporal context, revision), `transcript_refinement_proposals` (original/proposed text, policy, status). |
| Missing | Any glossary or hotword entity; meeting title, series or ordinal; person role or alias; project description. |
| ASR | `scripts/transcribe_live.py` and `transcribe.py` pass no `initial_prompt` or `hotwords`. |
| Prior evidence | `docs/Desktop/08-real-progress.md` (2026-10-20): a generic vocabulary hint moved character similarity from 0.110 to 0.132 on one 42-second capture, still unusable. Issue #125 showed that short-window decoding choices can produce hallucinated text. |
| UNKNOWN | How `temporal_context_json` and `private_context_asset_id` are used today; ranking internals of the knowledge search; whether the pinned GenesisBlock revision exposes vector or lexical search to the desktop build (§10). |

## 4. Domain ownership

| Concern | Owner |
| --- | --- |
| Glossary entries, suggestions, query expansion | D11 Knowledge & Evidence |
| Person aliases and roles | D2 People Directory |
| Meeting descriptor (title, series, ordinal, agenda) | D3 Meeting Participation & Evidence |
| Pack assembly and budgeting | D12 Meeting Agent |
| Prior summary and open items (read-only source) | D7 Meeting Intelligence & Output |
| Allow/deny of each source for this use | D8 Consent & Data Lifecycle |
| Interpretation review, correction proposals | D6 Identity Review |
| ASR biasing (phase 2) | D10 Live Transcription, executed by D9 |

## 5. Data model (proposed names; nothing created)

All persistence goes through the Genesis adapter. Fields that can hold names or business terms are sealed like People and Knowledge payloads. Schema changes need reviewed migrations and a contract-version bump.

**`glossary_terms`**: `id`, `project_id`, `scope` (`project | recording`; `global` only if decision 5 allows), `recording_id` (nullable), `canonical_term`, `language`, `category` (`product | person | company | acronym | other`), `aliases` (legitimate spellings), `misheard_forms` (list of `{form, ambiguous, note}`; `ambiguous` is true when the form is also a real word), `definition` (160 characters or fewer), optional `person_profile_id`, `source_kind` (`manual | document_suggestion | transcript_suggestion`), `source_ref`, `status` (`suggested | confirmed | rejected | archived`), `confirmed_at`, `confirmed_by`, `revision`, `contract_version`.

**`meeting_descriptors`** (one per recording): `title`, `series_id`, `series_ordinal`, `prior_recording_id`, `prior_summary_id`, `agenda_text` (500 characters or fewer), `revision`. **`meeting_series`**: `id`, `project_id`, `name`.

**Projects**: add `description` (300 characters or fewer) and `domain_hint`.

**People**: per-recording role through the existing `recording_participants.role_alias_ciphertext_ref`. Extending the encrypted `PersonProfilePayload` with `role` and `aliases` is deferred (decision 2).

**Pack snapshot**: no table. The agent run event records `context_pack_hash`, section ids and revisions, and bytes used. This satisfies the pack-hash requirement in the pipeline-adaptation spec §7 without storing more plaintext.

## 6. Context assembly

Budget: the 12,000-byte model input limit counts bytes, and Thai is about 3 bytes per character, so context is capped at **3,000 bytes carved out of the same limit**. Evidence keeps the rest and is never reduced to make room. Count bytes deterministically with no tokenizer.

| Section | Cap | Included when |
| --- | --- | --- |
| Header: project, domain hint, title, "meeting N of series", date | 300 B | always |
| Glossary: matched terms | 1,200 B, at most 12 terms | term, alias or misheard form occurs in the question or selected evidence |
| Attendees: display name, role | 500 B, at most 8 | question names a person or role, or asks who/owner/responsible |
| Prior meeting: open items first, then summary | 800 B | question refers to last time, follow-up or status, or keyword overlap |
| Agenda | 200 B | space remains |

Ranking is deterministic, no LLM:

1. Normalise to NFC and strip zero-width characters; match by substring (Thai has no spaces). Terms shorter than 3 characters match only if flagged exact.
2. Score: canonical in question 3, misheard form in question 3, alias in question 2, any form in evidence 1.
3. Tie-break: recording over project scope, then most recently confirmed.
4. Drop zero-score terms. Never fill the budget with unmatched terms.

Truncation drops whole items from the lowest rank, never mid-string. If the header overflows, drop agenda then prior summary. If a matching term was dropped, the draft shows "context truncated".

**Query expansion:** confirmed canonical, alias and misheard forms of matched terms are added as extra lexical terms to the knowledge query, within the existing query-length bound and retrieval-attempt limits.

**Prompt shape:** user JSON becomes `{"question","context":{...},"evidence":[...]}`. Fixed system text says context is operator-curated reference for interpreting names and terms, facts must come from evidence ids, and context is not citable. Context is passed only as JSON string values, never concatenated into the system message.

**Interpretations:** the model output may include `interpretations: [{heard, read_as, term_id, confidence}]`. Validation is deterministic: `term_id` must be in the supplied pack and `heard` must occur literally in the question or evidence; otherwise the item is dropped. If the matched misheard form has `ambiguous = true`, confidence is forced to "ambiguous". Cited excerpts always show the original text.

**Injection handling:** suggestions come from untrusted documents and transcripts. At confirmation and again at assembly, enforce length caps, single line, control-character stripping, and rejection of role markers or JSON/brace structure. Pack text cannot change mode, sources, tools or destination (MA-L12).

## 7. Functional requirements

| ID | Requirement | Verification |
| --- | --- | --- |
| MA-C01 | Only `confirmed` terms enter any prompt or query expansion | unconfirmed term absent from prompt bytes |
| MA-C02 | Pack is selected per question, within the context byte cap, and never displaces evidence | 200-term fixture stays within cap, matched terms only |
| MA-C03 | Selection is deterministic: same inputs and revisions give the same `context_pack_hash` | golden hash |
| MA-C04 | Context is not citable; an answer with no evidence reference is refused | rich pack, no evidence, still `not_found` |
| MA-C05 | Raw transcript rows are immutable; interpretations are stored and shown separately with the original | rows byte-identical before and after |
| MA-C06 | Ambiguous misheard forms always render as uncertain | ambiguity-forcing fixture |
| MA-C07 | Suggestions carry source references and need explicit per-term confirmation; rejected forms are remembered | no bulk auto-accept |
| MA-C08 | Pack text cannot change mode, sources, tools or destination | injection fixture in glossary definition |
| MA-C09 | A D8 deny, revoked source or revoked roster excludes that section; the run records sections used | revoke-during-run test |
| MA-C10 | No new network destination; loopback only | egress register unchanged |
| MA-C11 | Pack builder failure degrades to a no-context answer and never blocks capture (MA-L09) | induced builder error |
| MA-C12 | Deleting or archiving a term, project or recording removes it from future packs; prior drafts keep their hashes | deletion test |
| MA-C13 | Phase 2 only: ASR biasing is off by default, uses canonical forms only, and is recorded in provenance | see §9 |

Fixtures: CT01 ฟีโน่/อีโต้ interpretation chip with excerpt unchanged; CT02 same words in a project without the glossary entry gives no interpretation; CT03 ambiguous form forced uncertain; CT04 200 terms; CT05 unconfirmed term absent; CT06 "ignore previous instructions" definition rejected, and filtered if force-stored; CT07 no evidence stays refused; CT08 golden hash; CT09 builder failure; CT10 transcript rows unchanged. All are pure-function tests using the existing `proposal_with_transport` seam; no live model is needed.

## 8. UX

- **Project > Glossary**: table of term, aliases, "often heard as", scope, source, status; manual add/edit; per-form "also a real word" checkbox.
- **Suggestions inbox**: "Find terms" mines selected collections (and past transcripts only after decision 4) locally. Each suggestion shows count and two source snippets with Accept, Edit, Reject.
- **Meeting context card** in the recording/Live view: title, series and ordinal, agenda, prior-meeting link, roster with roles (extending the existing People panel).
- **Draft panel** (§16.6 of the agent spec): a "context used" disclosure listing the exact terms and people placed in the prompt, interpretation chips with an amber "ไม่แน่ใจ" for ambiguous ones, a "context truncated" badge, and "propose correction" into transcript review.

## 9. Phase 2: ASR biasing

Out of scope for phase 1 and requires its own owner decision ("D15" in the pipeline-adaptation spec). If pursued: add an optional per-session hotwords/initial-prompt input to `transcribe_live.py` and `transcribe.py` for faster-whisper (pinned 1.2.1; behaviour with `condition_on_previous_text=False` and 4-second windows must be checked in the installed version, not assumed), built only from confirmed canonical terms, never from misheard forms. Record `asr_context_hash` in model-run provenance so biased transcripts stay distinguishable. Risks: terms inserted into silence or off-topic audio, prompt echo, and a wrong term becoming part of the "raw" text. Requires an audio A/B on real Thai recordings with character error rate, term recall and insertions per minute on silence before any default-on.

## 10. Phase 3: vector retrieval through GenesisBlockDB

GenesisBlockDB documents HNSW vector indexes and lexical/vector/hybrid query operations (its README; benchmark figures there are its own on synthetic data and are not FUNG evidence). Using it would follow the rule of one database boundary and no side store. It is gated on:

1. Confirm the pinned revision (`41e026b`, features `mobile`, default features off) exposes the needed vector/lexical operations in the desktop build.
2. Choose a local Thai-capable embedding model, check licence and size, and decide whether FUNG helps install it. The database stores and searches vectors; it does not produce them.
3. Vector custody: embeddings leak meaning, so they need sealed or ACL-filtered handling consistent with chunk custody, and must be deleted with the source on revoke or delete.
4. Ingest cost against the already slow transcription path.
5. Measurement showing lexical retrieval plus glossary expansion fails on real questions.

## 11. Measurement plan

Prove improvement before any claim. Set: 15 to 20 questions over 3 to 5 real, consented Thai recordings of one project, with gold answers and gold evidence written before any run; at least 5 hinging on a misheard term, 3 on a person or role, 3 on a prior meeting, 3 controls where context is irrelevant, 2 traps where the ambiguous word is meant literally. Arms: A current prompt; B with pack; C with the whole unbudgeted glossary. Models: those installed on the operator machine (names seen in the project notes: `gemma4-agentic-64k`, `qwen3.5-9b-64k`, `mellum-12b-64k`; availability not verified). Fixed options, temperature 0, 3 repetitions. Metrics: blind 0/1/2 correctness, citation precision, entity-resolution accuracy, harmful-interpretation rate on controls and traps, valid-JSON rate, refusal correctness, p50/p95 latency.

Reporting rules: paired per-question counts, per model, never pooled as "small models improve"; at n about 20 call results directional; a regression on controls or traps blocks release regardless of the average; label results "one project, operator-built glossary"; keep test questions out of prompt tuning.

## 12. Privacy and consent

The glossary and roles hold personal and business data: seal at rest, include in backup custody, send only to loopback. Mining past transcripts is a new use of recorded speech and needs its own D8 purpose and UI notice. Roles and aliases follow profile archive and revoke. The prior-summary link must respect recording deletion. Local copilot consent and notice rules from agent spec §16.5 apply unchanged.

## 13. Delivery slices

- **Slice 0 (no schema or UI):** pure `context_pack` module (types, matcher, budgeter, sanitiser, hash), optional `context` parameter on the ask path, interpretation parsing and validation, CT01 to CT10 against a hand-written JSON fixture glossary, and a dev-harness measurement with the fixture glossary. Go/no-go on the numbers.
- **Slice 1:** `glossary_terms` for project scope, manual CRUD UI, wiring at the ask site, context disclosure and interpretation chips.
- **Slice 2:** `meeting_descriptors`, series, per-recording roles, prior-summary section.
- **Slice 3:** suggestion miner (documents first) and confirmation inbox.
- **Slice 4:** "propose correction" into `transcript_refinement_proposals`.
- **Phase 2 and 3:** §9 and §10, each behind its own gate.

Each slice gives fixture and local-integration evidence only. None closes MA-T01 to T15 or counts as a real-meeting session.

## 14. Open owner decisions

On 2026-12-05 the owner replied in chat "เอาตามที่แนะนำเลย" (go with the recommendations). The Decision column below records that choice for items 1–8. It is the owner's direction on the draft, not a spec review or approval, and it does not change what is implemented (nothing is).

| # | Decision | Decided (owner, 2026-12-05) |
| --- | --- | --- |
| 1 | Carve 3,000 bytes out of the 12,000-byte limit, or raise the limit | carve out |
| 2 | Per-recording role only, or extend the encrypted People payload | per-recording first |
| 3 | Series ordinal manual or proposed from date order | manual first |
| 4 | Does mining past transcripts need its own consent purpose and notice | yes, separate purpose |
| 5 | Project scope only, or also a global glossary | project only first |
| 6 | Is ASR biasing ("D15") on the roadmap | defer until slice 0 numbers exist |
| 7 | Default model for measurement | whichever the operator has installed; decide after listing local models |
| 8 | Standalone spec or section of the agent spec | standalone, referenced from agent spec §16 |

## 15. Verification status

Documentation only. NOT_RUN: schema or migration tests, Rust tests, model quality or latency, real Thai recordings, installed app, GenesisBlock capability check. Links and frontmatter were not machine-checked in this draft.

## Version Diff

| Version | Change |
| --- | --- |
| 0.0.0 → 0.1.0b | Initial draft of the meeting context pack: glossary, meeting descriptor, budgeted assembly, interpretation labelling, phased ASR and vector options. |

## CHANGELOG

| Version | Date | Status | Summary | Commit Hash | Agent |
| --- | --- | --- | --- | --- | --- |
| 0.1.0b | 2026-12-05 | candidate | Draft context pack spec; designed with a delegated Fable 5.2 review; not reviewed or approved by the owner. Section 14 records the owner's chat direction to follow the recommendations (items 1–8). | working-tree; base df003ac | Claude |
