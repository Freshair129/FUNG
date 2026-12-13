---
version: "0.1.4b"
created_at: "2026-11-07"
last_update: "2026-12-06"
status: "beta"
superseded_by: null
attributes:
  domain: "programme-delivery"
  doc_type: "plan"
  scope: "Ordered FUNG delivery backlog for the current milestone"
  language: "English"
---

# FUNG delivery backlog

This is the ordered work list for the [roadmap](ROADMAP.md). Items are pointers
to owning plans and issues, which hold the specs. The lead keeps this list
current; GitHub stays authoritative for issue state.

Priorities: **P0** blocks the current milestone (M1). **P1** is needed for M1
but not on the critical path. **P2** is next milestone. **P3** is unscheduled.
Estimates are lead effort estimates in working days, including review and CI.

Owners: **Lead** is Claude (plan, review, merge). **Codex** is the executor
(`gpt-6-luna`/max for code, `gpt-6.1-terra`/high for tests). **Owner** is the
project owner, for decisions, hardware sessions and release actions.

## M1 — v0.1.2 endpoint-first (as of 2026-11-07)

| ID | Pri | Item | Owner | Est. | State | Depends | Link |
| --- | --- | --- | --- | --- | --- | --- | --- |
| B-01 | P0 | Merge PR #101 (#96 E07 diagnostic record) | Owner/Lead | <0.1 | Done 2026-11-07 (1c65caa) | — | PR #101 |
| B-02 | P0 | E2: PID mode experimental label and warning | Codex/Lead | 0.5 | Done 2026-11-07 (PR #102, afb2f85) | — | [E2](../plans/2026-11-07-endpoint-first-release-plan.md) |
| B-03 | P0 | E3 + E3-G: Live endpoint-routing UI and fail-closed legacy job guard | Codex/Lead | 1 | Done 2026-11-07 (PR #102, afb2f85) | — | [E3](../plans/2026-11-07-endpoint-first-release-plan.md) |
| B-04 | P0 | Decide mic capture in routed mode | Owner | decision | Decided 2026-11-07: include mic (delegated to lead) | B-03 | [Open gaps](../plans/2026-11-07-endpoint-first-release-plan.md) |
| B-05 | P0 | E4: transcription for routed recordings (spec, code, tests) | Lead → Codex | 2–3 | Done 2026-11-07 (PR #103) | B-03, B-04 | [E4](../plans/2026-11-07-endpoint-first-release-plan.md) |
| B-06 | P0 | E6: routed mic integration | Codex/Lead | 1–3 | Done 2026-11-08 (PR #104, e7608d0) | B-04 | — |
| B-07 | P0 | Build installed candidate and write the E5 runbook | Lead/Codex | 0.5 | Done 2026-11-08: candidate from e7608d0, [runbook](../plans/2026-11-08-e5-installed-endpoint-acceptance-runbook.md) | B-02, B-03, B-05 | [Routing Task 4](../plans/2026-10-25-dedicated-endpoint-routing-plan.md) |
| B-08 | P0 | E5: installed endpoint acceptance session | Owner + Lead | 1–2 | Ready for owner session. 2026-12-03: installed reruns (2026-11-25) found defects fixed at source (B-40); no passing E5 report in `docs/verification`, so not accepted | B-07 | same |
| B-09 | P0 | #94 installed delayed-playback alignment retest | Owner + Lead | 0.5 | Open | B-07 | Issue #94 |
| B-10 | P1 | #79 standalone transcription through durable restart | Codex/Lead | 0.5–1 | Open | B-07 | Issue #79 |
| B-11 | P1 | #81 shell layout / nested scroll native visual check | Codex (Terra) | 0.5 | Open | B-07 | Issue #81 |
| B-12 | P1 | Update v0.1.2 release notes and 08-real-progress to the endpoint-first gate | Lead | 0.25 | — | B-08 | [v0.1.2](../releases/v0.1.2.md) |
| B-13 | P1 | Packaged build, installer smoke, release integrity gates | Lead | 0.5 | — | B-08 | [Release spec](../specs/2026-08-14-desktop-live-meeting-public-release.md) |
| B-15 | P1 | PID recording Archive badge (needs a native recording-level source marker; E2.3 stopped) | Lead → Codex | 0.5–1 | Draft spec written 2026-12-05 ([spec](../specs/2026-12-05-pid-recording-source-marker-spec.md)); owner decision on option A/B pending | B-02 | [Open gaps](../plans/2026-11-07-endpoint-first-release-plan.md) |
| B-14 | P0 | Merge, tag v0.1.2, publish, web promotion | Owner | — | — | all P0 | Owner action |

Critical path: B-03 → B-04 → B-05 → B-07 → B-08 → B-14.

## Merged on main since 2026-11-08 (as of 2026-12-03)

Recorded from `git log --merges` and `gh pr list --state merged`; merge dates are
GitHub UTC times. "Source/test" means Rust/frontend/script tests and CI only.
Nothing below is accepted on an installed build, hardware or by the owner unless
a [verification report](../verification/) says so; none of it is in a release.
Installed observations quoted from PR descriptions are not verification reports.

| ID | Item | PR / issue | Merged | Verification level |
| --- | --- | --- | --- | --- |
| B-40 | Routed capture fixes found in E5 installed reruns: project on first routed Start (#106), mic arming (#107), live durations (#110), sink headroom (#113), clock base (#115), fresh source ids, sink-fault attribution (refs #112), transcript language (#125), default-role move (#126), writer overflow after ~11 min (#135, GenesisBlock pin) | PR #108, #109, #111, #114, #116, #123, #124, #132, #133, #136 | 2026-11-08 to 2026-11-25 | Source/test. Installed rerun after the fixes is pending; the >11 min installed recording was not run (PR #136). #112 and #134 remain open |
| B-41 | In-app speaker diarization add-on (#137): wheel install, token and gated-model fetch, remove; spec approved 2026-11-26 | PR #138 (spec), #141 | 2026-11-26, 2026-11-27 | Source/test. PR #141 reports an installed NSIS UAT (install, cancel, links, bad token, remove) on a separate test identity, not recorded in `docs/verification`. A real token, model download and diarizing a real recording were not verified |
| B-42 | Meeting tasks (spec approved 2026-11-29): P1 local review/assign (FR-118/119), P3 Zuri dispatch (FR-121/123), P2 CSV and Minute of Note export (FR-120), P4 Trello and Notion dispatch (FR-122; Jira deferred). Dispatch is off by default behind `FUNG_TASK_DISPATCH` flags | PR #143 (spec), #144, #145, #146, #147 | 2026-11-28 to 2026-11-29 | Source/test with fake transports. No real Zuri, Trello or Notion, no Excel/save-dialog check, no installed UAT. PR #148 (contract alignment) is open, in review |
| B-43 | Voice identity: P0 spec v0.3.0b, data contract and tests (#149); P1 meeting roster and confirmed-name resolver (#150); P2 offline qualification harness (#151); P3b embedding worker, not wired into the app (#158) | PR #149, #150, #151, #158 | 2026-12-02 | Source/test. Model qualification is NOT_RUN (needs consented corpus and owner approval to download models); the ECAPA path in the worker was not run; P1 was not tried in the running app. P3a (PR #156) is open, in review |
| B-44 | Fixes: summary echoing the schema template (#127), stale transcription banner (#128), silent queued-export wait (#131), E5 runbook UI blocks (#130, docs), routed plan restore and close-time wait (#129) | PR #153, #154, #155, #157, #159 | 2026-12-02 to 2026-12-03 | Source/test. Not tried in the installed app; PR #159 lists a manual installed test as needed before release |
| B-45 | App icons and breathing glow; home hero illustration | PR #139, #140 | 2026-11-27 | Source/test and dev-browser view only; not checked on an installed taskbar or Tauri window |
| B-46 | Dependabot `/scripts` resolves with Python 3.11 | PR #142 | 2026-11-28 | Local resolve check only; see B-21 |

In review (open PRs, not done) as of 2026-12-03: #156 voice identity P3a, #148
meeting-task dispatch contract alignment, #152 `cookie` dependency bump. As of
2026-12-06 #148 and #152 are merged; #156 was not re-checked.

## Merged on main 2026-12-03 to 2026-12-06 (as of 2026-12-06)

Same rules as the section above: source/test and CI only unless a
[verification report](../verification/) says more. Nothing here is human-accepted.

| ID | Item | PR | Verification level |
| --- | --- | --- | --- |
| B-47 | Product MCP: MCP-02 job list paging with sealed cursors (#162) and lead-agent acceptance record (#166); MCP-05 read tools for projects, recordings, transcripts (#169), metadata-only summary and export lists (#175), review fixes (#176); MCP-03 `fung.recording.sources.list` (#177, #178) | #162, #166, #169, #175, #176, #177, #178 | Source/test with fake probes. MCP-02 accepted by the lead agent under owner delegation, not human acceptance. MCP-03 and MCP-05 are IN_PROGRESS in the [DAG](../plans/2026-10-20-product-mcp-execution-dag.json): no real-device run, no installed app, no real MCP client |
| B-48 | MCP-04 capture control plan (candidate) with 4 owner decisions | #179 | Docs only. Nothing built; blocked on MCP-03 acceptance and the decisions |
| B-49 | `fung-cli` read-only commands over the local API (#170); plain-text and JSON transcript export (#160); recording/project delete and retention spec (candidate, #163) | #160, #163, #170 | Source/test; spec needs owner decisions |
| B-50 | Fixes and tests: people key never silently re-minted (#168), routed transcription revoke explanation (#171, refs #134), playback queued-executor race test (#164), static accessibility checks (#165) | #164, #165, #168, #171 | Source/test. #134 auto pause/resume decision still open |
| B-51 | Meeting agent local copilot and context pack specs (#172, #173); selected-application source marker spec (#174, B-15 option A/B pending) | #172, #173, #174 | Docs only; owner decisions pending |
| B-52 | Whole-system wireframes and wireflows (Desktop, Settings/MCP, Landing/Web/Mobile) and 11 UI gaps found while drawing them | #180 | Docs only, drawn from source; Mermaid not rendered locally |
| B-53 | Visible errors for cloud-provider load/clear/policy failures and mobile diarization start (two of the gaps from B-52) | this change | Source/test: `tsc`, Vite build and 23 related Node tests. Not seen in a running app |

Open UI gaps from B-52, none fixed yet: Home mic says hold-to-talk but handles click
only; inert controls (Notes filter chips, note-detail sparkles button, Story
"ตัวเลือก", Processing "พรีเซ็ตของคุณ", Landing sample-audio button); Home
"next meeting" card has no data source; routed capture has no level meter (B-32);
Appearance is not persisted; Timeline and Graph have no bottom-nav slot;
`ExternalMeetingToolsPanel` is behind a build flag.

## Maintenance (any time)

| ID | Pri | Item | Owner | Est. | State | Link |
| --- | --- | --- | --- | --- | --- | --- |
| B-20 | P1 | Dependabot #90/#92: rebase on current `main`, merge when CI passes | Lead | 0.1 | Frontend CI failed on a stale base. 2026-12-03: both PRs are closed, not merged | PR #90, PR #92 |
| B-21 | P1 | Dependabot security job fails resolving `filelock` (unresolvable dependency) | Lead | 0.25 | Open. 2026-12-03: PR #142 (merged 2026-11-28) pins `/scripts` to Python 3.11; not confirmed by a Dependabot run, and `filelock` may still have no patched version | Actions "Dependabot Updates", PR #142 |
| B-22 | P2 | Remove Cargo lane `F:\cargo-lanes\fung-issue96-w1-20261107` (machine-local) | Lead | <0.1 | — | — |
| B-23 | P2 | Codex local build admission blocked by concurrent-growth policy; agree a standing storage budget so Codex can run Cargo locally | Owner + Lead | decision | Open | `~/.codex/policies` |

## M2 and later

| ID | Pri | Item | Owner | Link |
| --- | --- | --- | --- | --- |
| B-30 | P2 | E3b: routed capture Product MCP adapters | Codex/Lead | [E3b](../plans/2026-11-07-endpoint-first-release-plan.md) |
| B-31 | P2 | Product MCP stages after MCP-02 | Codex/Lead | [MCP roadmap](../plans/2026-10-20-product-mcp-feature-roadmap.md) |
| B-32 | P2 | Live level meter for routed sources (native `capture-route-level` event, ~10 Hz peak/RMS per source). Implemented in PR, awaiting running-app check (real endpoints: rate, CPU, screen reader) | Codex/Lead | [Design](../specs/2026-12-13-routed-source-level-meter-design.md), [Open gaps](../plans/2026-11-07-endpoint-first-release-plan.md) |
| B-33 | P2 | #82 reference dashboard layout | Codex/Lead | Issue #82 |
| B-34 | P3 | Re-plan master-plan Phases 3–5 against current truth | Lead + Owner | [Master plan](../plans/2026-08-09-fung-master-implementation-plan.md) |
| B-36 | P3 | OpenThai2.1 ASR Edge as an opt-in CPU batch lane (draft spec 2026-12-06; owner questions Q1–Q8, license revenue gate first) | Lead + Owner | [Spec](../specs/2026-12-06-openthai-edge-asr-candidate.md) |
| B-35 | P3 | #96 PID Stop/Resume loss: experimental-mode defect, no repair path | — | Issue #96, [RCA](../verification/rca/2026-11-01-issue-96-pid-audio-gap-rca.md) |

## CHANGELOG

| Version | Date | Summary | Agent |
| --- | --- | --- | --- |
| 0.1.4b | 2026-12-06 | Added merged-since-2026-12-03 section (B-47 to B-53) and the open UI gap list. No M1 gate closed. | Claude (lead) |
| 0.1.3b | 2026-12-03 | Added merged-since-2026-11-08 section (B-40 to B-46) with verification levels; B-08, B-20, B-21 state notes. No M1 gate closed. | Claude (lead) |
| 0.1.2b | 2026-11-08 | B-06 done; B-07 candidate and E5 runbook done; B-08 ready. | Claude (lead) |
| 0.1.1b | 2026-11-07 | B-02, B-03, B-05 done; B-06 spec next. | Claude (lead) |
| 0.1.0b | 2026-11-07 | First consolidated backlog for M1 (v0.1.2 endpoint-first), maintenance, M2+. | Claude (lead) |
