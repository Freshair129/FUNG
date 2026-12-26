---
title: "Log to disk and export diagnostics (ENG-07)"
status: candidate
date: 2026-12-26
owner: Lead (agent-authored; owner asked for ENG-07 on 2026-12-26)
---

# Log to disk and export diagnostics

A release build is a Windows GUI program, so everything the backend wrote to stderr was lost. A user's problem could not be diagnosed afterwards.

## What it does

- `logging.rs`: `log_line!` replaces `eprintln!` in production code. It writes to stderr and to `<app data>/logs/fung.log`, rotating at 1 MiB with four older files. Panics are recorded too.
- Each line is redacted before it reaches disk: absolute paths, URL path and query, email addresses, tokens and the Windows user name.
- Worker stderr and panic messages can quote what was said, so non-ASCII text and backtick-quoted spans are removed as well.
- `diagnostics.rs`: Settings, "ระบบและประสิทธิภาพ", "ส่งออกข้อมูลวินิจฉัย" saves a zip with `summary.txt` (version, OS, CPU, memory, graphics adapters, free space) and the log files. Files are taken by name from the log folder only.
- Nothing is sent anywhere. The user chooses where the file goes.

## Limits

- Redaction is pattern based. English speech quoted unmarked in a worker's error message would pass.
- Relative paths are not treated as paths.
- Errors in the web view are not logged yet (ENG-08).
- The Windows knowledge-parser sandbox (`meeting_knowledge_windows.rs`) still writes to stderr only: an integration test compiles that file on its own.
- The graphics entry is the adapter name only, with no video memory size.

## Checks

Run on 2026-12-26 on one Windows 11 machine:

- `cargo test`: 1,435 library tests passed, 0 failed, 20 ignored; integration tests passed. `cargo clippy --all-targets -D warnings` and `cargo fmt --check` passed. After the later Windows-version fix only the 11 logging and diagnostics tests and clippy were rerun.
- Front end: desktop bootstrap, egress, shell, integration, design-system accessibility, traceability and CI-coverage suites passed. `tsc --noEmit` passed before the added test.
- Debug build on an isolated profile: the log file was written, the export button opened the save dialog, the zip held `summary.txt` and `logs/fung.log` only, with no user name or `C:\Users` path, and closing the app added the exit line.
- That run showed the OS as 6.2; `RtlGetVersion` replaced `GetVersionExW` and the unit test now requires `10.`. The fixed build was not exported from the app again.

Not exercised in the app: a panic, rotation, and cancelling the save dialog.
