---
version: "0.1.1b"
created_at: "2026-12-03"
last_update: "2026-12-03"
status: "beta"
superseded_by: null
attributes:
  domain: "local-api-cli"
  doc_type: "plan"
  scope: "Read-only fung-cli commands over the loopback local API"
  language: "English"
---

# fung-cli read-only commands

This plan adds the read-only slice of the local CLI. It does not choose the
full CLI scope: [GAP-11](../verification/2026-09-23-fung-gap-analysis.md)
leaves that to the product owner. Only commands that
[`contracts/fung-cli-v1.yaml`](../../contracts/fung-cli-v1.yaml) defines and
that map to a read-only route in
[`contracts/local-api-v1.yaml`](../../contracts/local-api-v1.yaml) are in
scope. No write, import, delete or export command is added.

## 1. Prerequisites

- Desktop app running with the local API started (`start_local_api`).
- The user copies the connect URL (`http://127.0.0.1:PORT/#TOKEN`) from the
  desktop and exports it as `FUNG_CONNECT_URL`. The token is per launch and
  never persisted, so the CLI cannot discover it on its own. It is read from
  the environment only, not from a flag, so it does not appear in the process
  list.

## 2. Command map

| CLI command (contract) | Local API route (contract) | State before this plan | Action |
| --- | --- | --- | --- |
| `fung project list [--json]` | `GET /projects` → `items: Project[]` | Route missing | Add route + command |
| `fung transcript show --project-id <id> [--json]` | `GET /transcripts/{project_id}` → `speakers`, `segments` | Only `GET /recordings/{id}/transcript` exists | Add route + command |
| `fung job list [--project-id] [--status] [--json]` | `GET /jobs?project_id&status&type` → `items: Job[]` | Only `GET /jobs/{id}` exists | Add route + command |
| `fung summary list --project-id <id> [--json]` | `GET /summaries/{project_id}` → `items: Summary[]` | Route missing | Add route + command |

Skipped:

- `recording list`: the CLI contract defines no such command, although the
  API serves `GET /recordings`. Adding it needs a contract change first.
- `project show`, `layer list`, `intent list`: defined in the CLI contract but
  not requested in this slice; candidates for the owner's GAP-11 pick.
- `doctor`: checks microphone and model providers, which the local API does
  not expose.
- Every write command (`project create`, `record *`, `transcript
  rename-speaker`, `job retry/cancel`, `export create`).

## 3. Route rules

- The new routes sit behind the existing per-launch bearer token check
  (`authorized`), unchanged.
- The local API contract scope is "loopback-only". The new routes therefore
  answer `403 LOOPBACK_REQUIRED` on the opt-in LAN listener, using the same
  `integration_loopback` check that already guards the meeting-task
  integration. Existing routes keep their current LAN behaviour.
- Response bodies carry only the fields the contract types list, in the
  contract's snake_case names. Unknown project ids return `404 NOT_FOUND`.
- `GET /jobs` is a deliberate narrowing of the contract `Job.input_refs`.
  Before this route a caller needed a job id to see one job; the list returns
  all of them at once, and import jobs store the raw source file path while
  URL ingest stores the URL, which can be a signed URL carrying a secret
  (`create_import_job`). So in the list only, UUID-shaped ids and
  `transcription-mode:` refs are kept, `enrollment:` refs are dropped (as the
  product MCP does), and every other value becomes `"redacted:source"`.
  `GET /jobs/{id}` is unchanged. The narrowing is noted in
  `contracts/local-api-v1.yaml` (0.1.1b).
- `GET /jobs` returns at most the newest 500 jobs after filtering, in the
  desktop list's order (newest `created_at` first). `status` and `type` must
  be a known `JobStatus` or job type (the contract's `JobType` plus
  `zoom.import`, `graph.build`, `transcript.retry`,
  `voice.identity.enroll`); anything else is `400 INVALID_FILTER`.
- `Project.storage_path` is returned as the contract defines it. It is the
  user's own project folder, served on loopback only behind the token; kept
  as a reviewed decision, not an oversight.
- `GET /transcripts/{project_id}` concatenates the project's recordings,
  oldest first, through the existing `transcript_view` read, so recording
  scoping is unchanged. Residual: the response is unbounded in size, because
  the contract defines no paging for it; the CLI caps a response at 64 MB and
  reports a larger or truncated body as `BAD_RESPONSE`.

## 4. CLI behaviour

- HTTP/1.1 over `TcpStream` to the loopback address only. A connect URL whose
  host is not `127.0.0.1`, `localhost` or `[::1]` is rejected before any
  connection is made.
- Human output by default (tables or compact text). `--json` prints
  `{"ok":true,"data":...}` to stdout. Errors go to stderr; with `--json` they
  use the contract `standard_error` shape.
- The token and the connect URL are never printed.
- Exit codes. The contract only requires non-zero on error, so this plan fixes
  them: `0` success, `1` server unreachable, server error or a malformed
  success body, `2` usage error, rejected filter (`400`) or
  missing connect URL, `3` unauthorized (`401`) or loopback refused (`403`),
  `4` not found (`404`).
- `fung-cli health [genesis-path]` stays as it is (direct ledger open).

## 5. Tasks

1. Add the four routes in `src-tauri/src/local_api.rs`; extract the job read
   in `lib.rs` so `list_jobs` and `GET /jobs` share it.
2. Add `src-tauri/src/cli_client.rs` (argument parsing, connect-URL parsing,
   HTTP client, formatting) and route `fung-cli` commands through it.
3. Update the local API row in the
   [egress register](../appendices/E-egress-register.md).

## 6. Verification

- Unit tests: argument parsing, connect-URL parsing, output formatting.
- Integration tests in `local_api.rs` tests: run the CLI against an in-process
  listener (`spawn_acceptance_listener`) on a seeded ledger, plus server down,
  wrong token, unknown project, malformed success body, `/jobs` redaction,
  bound and filter validation, and the LAN refusal through `respond`, the
  listener-aware handler `handle_stream` calls (no test opens a real LAN
  socket).
- `cargo fmt --check`, `cargo clippy --lib --bins --all-targets -D warnings`,
  `cargo test --lib --bins`, `npm run test:local-api-client`, the
  `recordingOutput` test that reads `local_api.rs`, and `git diff --check`.

## 6a. Second independent review (2026-12-03)

Fixed: terminal control characters stripped from human output; `/jobs` now also
redacts `output_refs` and path/URL-looking `error_message`; contract read
routes refuse `?token=`; flag values may not start with `--`. Recorded, not
fixed: `GET /jobs/{id}` still returns raw `input_refs` and is reachable on the
LAN listener (pre-existing; follow-up), per-recording `transcript_view` cost.
Also: `job_from_row` now accepts JSON-array columns as the ledger returns them.

## 7. Exit gate

All checks above pass. This is an agent self-review of the plan, not owner
approval; the GAP-11 scope decision is still open.
