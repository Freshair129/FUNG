---
version: "0.1.0b"
created_at: "2026-12-03"
last_update: "2026-12-03"
status: "draft"
superseded_by: null
attributes:
  domain: "product-mcp"
  doc_type: "plan"
  scope: "MCP-05 project, recording and transcript read tools"
  language: "English"
---

# Product MCP MCP-05 — project, recording and transcript reads

This plan covers the first slice of DAG node MCP-05 in the [product MCP execution DAG](2026-10-20-product-mcp-execution-dag.json) (wave W1/W2 of the [roadmap](2026-10-20-product-mcp-feature-roadmap.md)). It adds read tools (three in slice 1, two metadata lists in slice 2) to the loopback product MCP server in `src-tauri/src/product_mcp.rs`. It is a plan and a record of the implemented design, not acceptance evidence.

## Prerequisites and dependencies

- MCP-05 depends on MCP-01 and MCP-02 only; it does not depend on MCP-03 or MCP-04.
- MCP-01 is `ACCEPTED`. The DAG on this branch still records MCP-02 as `REVIEW`; the lead reported MCP-02 as accepted and authorized this work. The DAG dependency policy requires `ACCEPTED`, so MCP-05 cannot move past `REVIEW` until the MCP-02 acceptance is recorded in the DAG.
- Contract: [product-mcp-v2.yaml](../../contracts/product-mcp-v2.yaml) v0.1.6b (candidate). Before this change the MCP-05 family listed tool names and scopes only.

## Tools

All three tools need `workspace.read`, are visible in `tools/list` only to grants with that scope, are read-only (`readOnlyHint: true`), and use the job list's pagination rules: `page_size` 1–100 (default 20), opaque `cursor`, `next_cursor == null` as the only end signal, short or empty pages allowed.

| Tool | Input | Output (success) |
|---|---|---|
| `fung.project.list` | `page_size`, `cursor` | `items[]` of `{project_id, name, created_at, updated_at}`, `next_cursor` |
| `fung.recording.list` | optional `project_id`, `page_size`, `cursor` | `items[]` of `{recording_id, project_id, source, status, duration_ms, created_at, updated_at}`, `next_cursor` |
| `fung.transcript.get` | required `recording_id`, `page_size`, `cursor` | `{recording_id, project_id, recording_status, items[], next_cursor}`; each item `{segment_id, start_ms, end_ms, text, speaker_id, speaker_label, confidence}` |

The full JSON schemas live in the contract as single-line JSON, so a Rust test compares them with the runtime `tools/list` output.

Order is the primary key of the listed table (project, recording or segment id), not time. Transcript clients sort segments by `start_ms`. The read source is the Desktop `transcript_segments` table, the same one the Desktop transcript view and subtitle export read.

## Security mapping

| Rule | Enforcement | Tests (`product_mcp::library::tests`) |
|---|---|---|
| 1. Grant-scoped access only | Every row passes `Grant::permits_project`, as in `fung.job.list`. A `project_id` filter is checked against the grant before the store is read. Tool visibility and scope checks reuse `call_tool`. | `project_list_returns_only_granted_projects_without_paths`, `recording_list_filters_by_grant_and_project_without_paths`, `library_tools_are_grant_scoped_through_dispatch_and_audited_without_content` |
| 2. Anonymous transcripts | Speaker labels come only from `speakers.display_name` of the recording's own project, read by primary key for the speakers on the page. No People, identity-link, roster, voice or vault table is read. MCP has no opt-in for named output, and none is added. | `transcript_get_returns_anonymous_display_name_labels`, `transcript_never_returns_confirmed_person_names` (confirms a person link to "Bob" through the real People path and shows the named resolver returns it while MCP output is unchanged) |
| 3. No hidden-project leakage | A missing object and an object in a project outside the grant return the same `resource.not_found` code, message and `resource_id` (the caller's input), decided before the cursor is read. Cursors are XChaCha20-Poly1305 sealed under the per-process key, with the tool, grant and filter as associated data. No counts or totals. | `missing_and_hidden_objects_return_identical_errors`, `library_cursors_are_sealed_and_bound_to_tool_grant_and_filter` |
| 4. Bounded reads | The `fung.job.list` keyed seek: one call reads at most 1,000 rows plus one lookahead row of the listed table, including hidden rows. Transcript segments are paginated; speaker lookups are at most one per distinct speaker on the page. | `library_reads_are_bounded_per_call_and_count_hidden_rows`, `transcript_pages_cover_every_segment_once_with_bounded_reads`, `library_page_size_bounds_and_default` |
| 5. Reads only, no paths | No writes except the existing audit row. `storage_path`, `input_path` and `canonical_audio_path` are never selected. The audit row records the recording id, not the text. | path assertions in the list tests; the audit assertion in the dispatch test |

Schema conformance: `library_tool_schemas_match_the_contract` compares the description, input schema, output schema, annotations and scopes with the contract; every happy-path test checks its output against the runtime output schema.

## Tasks

- [x] Generalize the sealed job-list cursor to a per-tool purpose. The job list's associated data is unchanged.
- [x] Add `product_mcp/library.rs` with the three tools, and register them in scopes, validation, visibility, capabilities (`library.read`) and `tools/list`.
- [x] Add the MCP-05 schemas to the contract as v0.1.6b (candidate).
- [x] Add tests in `product_mcp/library_tests.rs`.
- [x] Make two existing People test fixtures in `genesis_adapter::tests` crate-visible for the confirmed-name test.
- [x] Independent review by a read-only agent (2026-12-05, not human review): no grant-scope bypass and no high-severity finding. Fixed: foreign `speaker_id` no longer echoed; project name, recording source, summary/export kind and speaker label are cut at 1 KiB (test `long_labels_are_cut_so_lists_stay_under_the_reply_cap`); contract changelog refreshed.
- [ ] Review finding MEDIUM-1 (open): the transcript scan walks the whole `transcript_segments` table by primary key and filters by recording afterwards, so a recording whose rows sit behind many other rows gets empty pages with a cursor, and the count of empty pages is a weak size signal. Needs the same index as the next task, or a recording-keyed read in the adapter.
- [x] Review test gaps closed (2026-12-05): hostile `page_size`, unknown keys, bad cursor values, tampered, foreign-grant and re-filtered cursors, and scan caps with hidden rows, for `fung.summary.list` and `fung.export.list` (tests `summary_and_export_lists_reject_hostile_arguments_and_cursors`, `summary_and_export_scans_are_bounded_and_count_hidden_rows`).
- [x] `fung.summary.list` and `fung.export.list` (slice 2, 2026-12-05): metadata only. Summary items are `{summary_id, project_id, kind, created_at, updated_at}`; export items are `{artifact_id, project_id, kind, created_at}`. Summary `content`, `evidence_refs_json`, `model_run_id`, and export `file_path` and `source_layer_id` are never selected. Both take an optional authorized `project_id`. Summary text stays out because model output about a meeting can name confirmed people; a later `fung.summary.get` needs an owner decision on review state and naming. Tests: `summary_and_export_lists_are_metadata_only_and_grant_scoped`, `summary_and_export_lists_hide_missing_and_hidden_projects_identically`, `summary_and_export_lists_page_and_bind_cursors_to_their_tool`; the contract conformance test now covers both tools.
- [ ] Revision fields: the legacy `transcript_segments` store has no revision column. Exposing `transcript_revisions` or `transcript_projection` revisions is follow-up work.
- [ ] Time-ordered transcript paging needs an index on `transcript_segments (recording_id, start_ms, id)`, which is a schema migration and out of scope here.

## Verification

```text
cargo fmt --manifest-path src-tauri/Cargo.toml --all --check
cargo clippy --manifest-path src-tauri/Cargo.toml --lib --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --lib
npm run -s test:fung-workflow-mcp
npm run -s test:ci-coverage
git diff --check
```

Results are recorded in the [product MCP implementation report](../verification/implementation-reports/2026-10-20-product-mcp-implementation.md) addendum of 2026-12-03 (MCP-05).

## Exit gate

MCP-05 is `ACCEPTED` only when all five contract tools exist with reviewed schemas, the DAG exit criteria hold (bounded, paginated, permission-filtered lists; stable ids, revision, processing status and artifact references), MCP-02 is recorded as `ACCEPTED`, and an owner accepts the result. This slice leaves MCP-05 `IN_PROGRESS`.

## Independent security review (2026-12-03)

No ACL bypass found. Fixed: transcript pages now stop at a 200 KiB byte budget
(a next_cursor is returned) and one segment's text is cut at 64 KiB with a
`…[truncated]` marker, so a page can no longer exceed the 1 MiB reply cap and
turn into an HTTP 500; the tool description and contract state that segment
text is untrusted data, not instructions. Test: `transcript_pages_respect_the_byte_budget_and_cap_huge_segments`.
Accepted, not fixed: rows with a null required field are skipped; ids are not
length-limited beyond the request cap; the `library.read` capability feature is
not listed in the contract. MCP-05 acceptance stays blocked on MCP-02 owner review.

## Residual risks

- `speakers.display_name` is user-editable. If a user types a real name as a speaker label, the anonymous label carries it. This matches the anonymous subtitle export and the lead's rule.
- Segments come back in `segment_id` order, so a client must read the whole transcript to show it in time order.
- On a large workspace with a narrow grant, walks need many short or empty pages, and each call still costs one bounded scan.
