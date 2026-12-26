---
title: "Root error boundary (ENG-08)"
status: candidate
date: 2026-12-26
owner: Lead (agent-authored; owner asked for ENG-08 on 2026-12-26)
---

# Root error boundary

One render error used to leave an empty window. The desktop window has no frame, so nothing was left to read or to close it with.

## What it does

- `src/components/RootErrorBoundary.tsx` wraps the whole app in `main.tsx`, including lazy-loaded screens.
- The recovery screen shows the error text and offers reload and copy. In the desktop app it also offers "open log folder" and "close app". Close goes through the normal close path, which asks first while recording.
- The error is written to the log through `log_ui_error`, cut to 4,000 characters, with non-ASCII and backtick-quoted text removed (see the diagnostic-logs plan).

## Checks (2026-12-26)

- `tests/rootErrorBoundary.test.mjs`: a child that throws, the screen, the log call, and a log that fails. The server renderer does not run boundaries, so the test drives the two boundary steps with the error the child raised. `tsc`, `clippy -D warnings`, `fmt` and the logging and diagnostics unit tests passed. The full Rust suite was not rerun.
- Debug build on an isolated profile, with the settings screen temporarily made to throw: the recovery screen appeared, the log got the `[ui]` entry, reload brought the app back and closing worked.

## Not verified

- **Open log folder.** The dev app was started from a packaged host whose `AppData` is private to it, so Explorer reported the folder as unavailable. This needs a check with a normally started build.
- **Copy.** The first try, driven without a real click, fell back to the manual-copy message. A second clipboard path was added and not tried in the app.

## Limits

- Errors in event handlers and unhandled promises do not reach a boundary (ENG-09).
